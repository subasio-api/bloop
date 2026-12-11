import { isSpoken, newWords, type ClientMsg, type RoomCode, type ServerMsg } from '@bloop/shared';
import type { SignalSocket } from '../signalSocket.ts';
import { NostrKey, ROOM_KIND, ROOM_LIFETIME_S, isExpired, type NostrEvent } from './event.ts';
import { RelayPool } from './relays.ts';
import { storedHostMemory } from './hostMemory.ts';
import { InOrder } from './inOrder.ts';
import type { HostMemory } from './keeper.ts';
import { LobbyDesk } from './lobby.ts';
import { DeviceRoom, type Envelope } from './room.ts';
import { openBody, roomKeys, sealBody, type RoomKeys } from './roomKeys.ts';

const TICK_MS = 3_000;
/** Events older than this are leftovers (a relay that ignores EOSE order or expiry): ignored. */
const STALE_S = 120;

const isEnvelope = (v: unknown): v is Envelope => {
  const e = v as Envelope | null;
  return !!e && typeof e.f === 'string' && !!e.m && typeof e.m.t === 'string';
};

/**
 * Signaling through public Nostr relays: no server of our own. Every event is tagged with a topic made
 * from the room code, sealed with a key made from it, and signed by a key used for this session only.
 * The room itself (who is here, the host's door) is kept by the devices: see `DeviceRoom`. It carries no
 * relay frames: those go over the direct link or an iroh relay (`frameRoutes.ts`).
 */
export function openNostrSocket(
  code: RoomCode,
  id: string,
  query: () => Record<string, string>,
  relays: string[],
  /** Where a host keeps its room across reloads: by default this device's storage, under the topic. */
  memory?: () => HostMemory,
): SignalSocket {
  const me = new NostrKey();
  let keys: RoomKeys | undefined;
  let pool: RelayPool | undefined;
  let state: SignalSocket['state'] = 'connecting';
  let closed = false;
  // Sealing and opening are async: chains keep both directions in order.
  let outTail: Promise<unknown> = Promise.resolve();
  let inTail: Promise<unknown> = Promise.resolve();
  /** Host of a room with a secret: answers those who ask for it by the spoken code (`lobby.ts`). */
  let desk: LobbyDesk | undefined;
  let words = code.password;
  const toApp = (m: ServerMsg) => s.onMessage(JSON.stringify(m));
  const deskWords = () =>
    desk
      ?.setWords(code.nameplate, words)
      .then(() => !closed && desk!.listen(relays))
      .catch((err) => console.warn('bloop lobby', String(err)));

  const send = (content: string) =>
    pool!.publish(me.sign(ROOM_KIND, [['d', keys!.topic]], content, Date.now(), ROOM_LIFETIME_S));
  /** The goodbye, sealed ahead of time as the room would send it now: see `onHide`. */
  let bye: string | undefined;
  const sealBye = async () => {
    if (keys) bye = await sealBody(keys, me.pubkey, room.envelope({ t: 'bye' }));
  };

  /** How many messages this session has published: each carries its count, so others keep their order. */
  let sent = 0;
  const room = new DeviceRoom(
    id,
    {
      toApp,
      publish: (e: Envelope) => {
        outTail = outTail
          .then(async () => {
            if (!keys || !pool) return;
            send(await sealBody(keys, me.pubkey, { ...e, n: sent++ }));
            // What it says of us (host, let in) may have changed with what we just said.
            await sealBye();
          })
          .catch((err) => console.warn('bloop nostr send', String(err)));
      },
      // Three wrong codes: new spoken words. The room and its links stay (they go by the secret).
      wordsChanged: () => {
        words = newWords();
        void deskWords();
        toApp({ t: 'code', password: words, pausedUntil: room.spokenPausedUntil(Date.now()) });
      },
    },
    // The room opens only once the keys exist.
    memory ?? (() => storedHostMemory(`nostr:${keys!.topic}`)),
  );

  // Relays don't keep a sender's order (`inOrder.ts`). The goodbye carries no count: it goes at once.
  const order = new InOrder<Envelope>((from, body) => room.receive(body, from, Date.now()));
  const onEvent = (ev: NostrEvent) => {
    if (!keys || ev.pubkey === me.pubkey || ev.kind !== ROOM_KIND) return;
    if (!ev.tags.some((t) => t[0] === 'd' && t[1] === keys!.topic)) return;
    const now = Date.now() / 1000;
    if (now - ev.created_at > STALE_S || isExpired(ev, now)) return;
    const k = keys;
    inTail = inTail
      .then(async () => {
        const body = await openBody(k, ev.pubkey, ev.content);
        if (isEnvelope(body)) order.push(ev.pubkey, (body as { n?: unknown }).n, body);
      })
      .catch((err) => console.warn('bloop nostr receive', String(err)));
  };

  const onCount = (open: number) => {
    if (closed) return;
    if (open > 0 && state !== 'open') {
      state = 'open';
      s.onOpen();
      room.start(query(), Date.now());
      if (room.isHost && code.secret && isSpoken(words) && !desk) {
        desk = new LobbyDesk(code.secret, room);
        void deskWords();
      }
    } else if (open === 0 && state === 'open') {
      state = 'connecting';
      s.onClose(1006);
    }
  };

  const tick = setInterval(() => {
    room.tick(Date.now());
    // Being let in arrives without anything sent: keep the goodbye's "let in" mark current.
    void sealBye().catch((err) => console.warn('bloop nostr bye', String(err)));
  }, TICK_MS);

  // A closing tab can't wait for sealing (async), so its goodbye was sealed before: sign it (sync) and
  // send it now. Without it the others wait for the heartbeat to stop (EXPIRE_MS), and until then
  // they don't take a host who comes back in a new tab as the host.
  const onHide = () => {
    if (!closed && state === 'open' && bye) send(bye);
  };
  const onShow = (ev: PageTransitionEvent) => {
    if (ev.persisted && !closed && state === 'open') room.greet(Date.now());
  };
  addEventListener('pagehide', onHide);
  addEventListener('pageshow', onShow);

  const s: SignalSocket = {
    onMessage: () => {},
    onOpen: () => {},
    onError: () => {},
    onClose: () => {},
    send(data) {
      room.client(JSON.parse(data) as ClientMsg);
    },
    get backlog() {
      return pool?.backlog ?? 0;
    },
    get state() {
      return state;
    },
    reconnect: () => pool?.retry(),
    close() {
      if (closed) return;
      closed = true;
      state = 'closing';
      clearInterval(tick);
      removeEventListener('pagehide', onHide);
      removeEventListener('pageshow', onShow);
      room.stop();
      order.close();
      desk?.close();
      // Let the goodbye leave before the sockets close.
      void outTail.finally(() => {
        pool?.close();
        state = 'closed';
      });
    },
  };

  void roomKeys(code)
    .then((k) => {
      if (closed) return;
      keys = k;
      const filter = () => ({
        kinds: [ROOM_KIND],
        '#d': [k.topic],
        since: Math.floor(Date.now() / 1000) - 30,
      });
      pool = new RelayPool(relays, filter, { onEvent, onCount, liveOnly: true });
    })
    .catch((err) => {
      console.warn('bloop nostr keys', String(err));
      s.onError();
    });
  return s;
}
