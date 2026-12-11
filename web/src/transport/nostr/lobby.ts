import { NostrKey, ROOM_KIND, isExpired, type NostrEvent } from './event.ts';
import { RelayPool } from './relays.ts';
import { lobbyKeys, openBody, sealBody, type RoomKeys } from './roomKeys.ts';

/**
 * The lobby: where someone who has only a room's spoken code (number and two words) asks its host for
 * the room's 128-bit secret, which links and QR codes carry. It is keyed by the whole spoken code, so a
 * wrong word finds nobody. Once the secret is here the room is joined as from a link: the host's Allow
 * still decides who comes in.
 */
export type LobbyWire =
  | { t: 'ask' }
  | { t: 'secret'; to: string; s: string }
  /** Spoken joins are paused (three word changes in ten minutes) until `until` (ms). */
  | { t: 'paused'; to: string; until: number };

export type AskResult = { secret: string } | { paused: number } | undefined;

/** A lobby event lives this long on a relay that keeps it (NIP-40). */
const LOBBY_LIFETIME_S = 60;
const ASK_EVERY_MS = 3_000;
/** As a joiner waits for a room (`NO_ROOM_MS`): nobody answered, so there is no such code. */
export const ASK_TIMEOUT_MS = 12_000;
const STALE_S = 120;
const SECRET = /^[A-Za-z0-9_-]{22}$/;

const isWire = (v: unknown): v is LobbyWire => {
  const w = v as LobbyWire | null;
  return !!w && (w.t === 'ask' || w.t === 'secret' || w.t === 'paused');
};

const fresh = (ev: NostrEvent, topic: string) => {
  const now = Date.now() / 1000;
  return (
    ev.kind === ROOM_KIND &&
    ev.tags.some((t) => t[0] === 'd' && t[1] === topic) &&
    now - ev.created_at <= STALE_S &&
    !isExpired(ev, now)
  );
};

/** Opens a lobby event's body, or undefined if it isn't one for these keys. */
export async function openLobby(keys: RoomKeys, ev: NostrEvent): Promise<LobbyWire | undefined> {
  if (!fresh(ev, keys.topic)) return undefined;
  const body = await openBody(keys, ev.pubkey, ev.content);
  return isWire(body) ? body : undefined;
}

export async function lobbyEvent(keys: RoomKeys, me: NostrKey, w: LobbyWire): Promise<NostrEvent> {
  const content = await sealBody(keys, me.pubkey, w);
  return me.sign(ROOM_KIND, [['d', keys.topic]], content, Date.now(), LOBBY_LIFETIME_S);
}

/**
 * Asks the host of the room with this spoken code for its secret. Undefined when nobody answers in
 * time (no such code, or its words changed).
 */
export async function askSecret(
  nameplate: string,
  words: string,
  relays: string[],
  timeoutMs = ASK_TIMEOUT_MS,
): Promise<AskResult> {
  if (!relays.length) return undefined;
  const keys = await lobbyKeys(nameplate, words);
  const me = new NostrKey();
  return new Promise<AskResult>((resolve) => {
    let done = false;
    let timer: ReturnType<typeof setInterval> | undefined;
    const finish = (r: AskResult) => {
      if (done) return;
      done = true;
      clearInterval(timer);
      clearTimeout(giveUp);
      pool.close();
      resolve(r);
    };
    const ask = () =>
      void lobbyEvent(keys, me, { t: 'ask' }).then((e) => !done && pool.publish(e));
    const pool = new RelayPool(
      relays,
      () => ({ kinds: [ROOM_KIND], '#d': [keys.topic], since: Math.floor(Date.now() / 1000) - 30 }),
      {
        liveOnly: true,
        onCount: (open) => {
          if (open === 0 || timer !== undefined || done) return;
          ask();
          timer = setInterval(ask, ASK_EVERY_MS);
        },
        onEvent: (ev) => {
          if (ev.pubkey === me.pubkey) return;
          void openLobby(keys, ev).then((w) => {
            if (!w || w.t === 'ask' || w.to !== me.pubkey) return;
            if (w.t === 'paused') return finish({ paused: w.until });
            if (SECRET.test(w.s)) finish({ secret: w.s });
          });
        },
      },
    );
    const giveUp = setTimeout(() => finish(undefined), timeoutMs);
  });
}

/** What the host's desk needs from its room. */
export interface DeskRoom {
  /** May it answer this asker (signing key) now? */
  mayAnswer(sender: string, now: number): boolean;
  /** Until when spoken joins are paused, if they are. */
  spokenPausedUntil(now: number): number | undefined;
}

/**
 * The host's side of the lobby, for its current spoken words, on relay connections of its own: asking
 * a relay again drops live events until it answers, which must never happen to the room's own.
 */
export class LobbyDesk {
  private keys?: RoomKeys;
  private me = new NostrKey();
  private pool?: RelayPool;

  constructor(
    private readonly secret: string,
    private readonly room: DeskRoom,
    private readonly publish: (e: NostrEvent) => void = (e) => this.pool?.publish(e),
  ) {}

  /** Listens on these relays from now on (and again after the words change). */
  listen(relays: string[]) {
    this.pool ??= new RelayPool(
      relays,
      () => ({
        kinds: [ROOM_KIND],
        '#d': this.keys ? [this.keys.topic] : [],
        since: Math.floor(Date.now() / 1000) - 30,
      }),
      {
        liveOnly: true,
        onCount: () => {},
        onEvent: (ev) => void this.handle(ev).catch((err) => console.warn('bloop lobby', String(err))),
      },
    );
    this.pool.resubscribe();
  }

  close() {
    this.pool?.close();
  }

  get topic() {
    return this.keys?.topic;
  }

  /** The words (and number) the lobby is found by, at first and after they change. */
  async setWords(nameplate: string, words: string) {
    this.keys = await lobbyKeys(nameplate, words);
  }

  /** An event with the lobby's topic. */
  async handle(ev: NostrEvent) {
    const keys = this.keys;
    if (!keys || ev.pubkey === this.me.pubkey) return;
    const w = await openLobby(keys, ev);
    if (w?.t !== 'ask' || keys !== this.keys) return;
    const now = Date.now();
    const until = this.room.spokenPausedUntil(now);
    let reply: LobbyWire | undefined;
    if (until !== undefined) reply = { t: 'paused', to: ev.pubkey, until };
    else if (this.room.mayAnswer(ev.pubkey, now)) reply = { t: 'secret', to: ev.pubkey, s: this.secret };
    if (reply) this.publish(await lobbyEvent(keys, this.me, reply));
  }
}
