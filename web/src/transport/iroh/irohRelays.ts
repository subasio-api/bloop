import { ed25519 } from '@noble/curves/ed25519.js';
import { b64, unb64 } from '../../lib/crypto.ts';
import { LANES, Lanes } from './lanes.ts';
import { RelayClient } from './relayClient.ts';

/**
 * Where a device listens on the iroh relay: its endpoint id for this session, and the relay.
 * `lanes`: the endpoint ids of its extra lanes (`lanes.ts`); older versions have none.
 */
export interface RelayCard {
  id: string;
  url: string;
  lanes?: string[];
}

export interface IrohRelayHooks {
  /** A sealed relay frame from a peer, in order. */
  onFrame(peerId: string, frame: Uint8Array): void;
  /** Frames can now reach `peerId` this way, or no longer can. */
  onReach(peerId: string): void;
  /** The relay says `peerId`'s endpoint left it (its page closed or lost the relay). */
  onLost(peerId: string): void;
  note(line: string): void;
}

/** Bytes a WebSocket may hold before its lane waits for it to drain. */
const PACE_BYTES = 2 * 1024 * 1024;

interface Remote {
  /** Its endpoint id on each lane in use, the first being its card's `id`. */
  keys: Uint8Array[];
  url: string;
  lanes: Lanes;
  /** `connect` ran for it. */
  connected?: boolean;
  /** The relay said it left, and nothing came from it since. */
  gone?: boolean;
}

/**
 * The relay route through iroh relays, for devices the Worker can't relay to (item 70). Each room
 * session is one endpoint per lane with keys made for it alone; it listens on the first relay in the
 * list, and reaches each device on the relay its card names. Nothing connects until a device needs it.
 * Every frame is sealed before it gets here: the relay sees random ids and ciphertext.
 */
export class IrohRelays {
  private readonly secrets = Array.from({ length: LANES }, () => ed25519.utils.randomSecretKey());
  private readonly keys = this.secrets.map((s) => ed25519.getPublicKey(s));
  private clients = new Map<string, RelayClient>();
  private remotes = new Map<string, Remote>();

  constructor(
    private readonly urls: string[],
    private readonly hooks: IrohRelayHooks,
  ) {}

  /** What to tell each device (sealed, through signaling). */
  get card(): RelayCard {
    return { id: b64(this.keys[0]), url: this.urls[0], lanes: this.keys.slice(1).map(b64) };
  }

  /**
   * A device told us where it listens. Only a relay this app may reach (the CSP names the same list)
   * is taken. `connect` says whether to go there now; else that waits for `connect(peerId)`.
   */
  meet(peerId: string, card: RelayCard, connect: boolean) {
    const keys = keysOf(card);
    if (!keys || !this.urls.includes(card.url)) {
      this.hooks.note(`iroh relay: ignored a card for ${card.url}`);
      return;
    }
    const was = this.remotes.get(peerId);
    // The same card again (signaling can say a message twice): the lanes carry on untouched.
    // Starting them over would lose what is in flight, and the file it belonged to would arrive damaged.
    if (was && was.url === card.url && was.keys.length === keys.length && was.keys.every((k, i) => equal(k, keys[i]))) {
      if (connect) this.connect(peerId);
      return;
    }
    const url = card.url;
    const wires = keys.map((key, lane) => ({
      out: (d: Uint8Array) => this.clients.get(clientId(url, lane))?.send(key, d),
      canSend: () => (this.clients.get(clientId(url, lane))?.backlog ?? 0) < PACE_BYTES,
    }));
    const lanes = new Lanes(wires, (frame) => this.hooks.onFrame(peerId, frame));
    this.remotes.set(peerId, { keys, url, lanes });
    // A new card: what was not delivered goes again, in order (the receiver skips any part that did arrive).
    for (const m of was?.lanes.takeUnacked() ?? []) lanes.send(m);
    if (connect) this.connect(peerId);
  }

  /** Go to the relays this device needs: ours, to hear it, and its own, to reach it, on each lane. */
  connect(peerId: string) {
    const r = this.remotes.get(peerId);
    if (!r || r.connected) return;
    r.connected = true;
    for (let lane = 0; lane < r.keys.length; lane++) {
      this.client(this.urls[0], lane);
      this.client(r.url, lane);
    }
    r.lanes.probe();
    if (this.clients.get(clientId(r.url, 0))!.up) this.hooks.onReach(peerId);
  }

  /** Can frames reach `peerId` this way now? */
  reaches(peerId: string) {
    const r = this.remotes.get(peerId);
    return !!r && !r.gone && !!this.clients.get(clientId(r.url, 0))?.up;
  }

  send(peerId: string, frame: Uint8Array) {
    this.remotes.get(peerId)?.lanes.send(frame);
  }

  /** Bytes for `peerId` not yet acknowledged, plus what its sockets hold. */
  backlog(peerId: string) {
    const r = this.remotes.get(peerId);
    if (!r) return 0;
    let n = r.lanes.backlog;
    for (let lane = 0; lane < r.keys.length; lane++) n += this.clients.get(clientId(r.url, lane))?.backlog ?? 0;
    return n;
  }

  forget(peerId: string) {
    this.remotes.get(peerId)?.lanes.close();
    this.remotes.delete(peerId);
  }

  close() {
    for (const id of [...this.remotes.keys()]) this.forget(id);
    for (const c of this.clients.values()) c.close();
    this.clients.clear();
  }

  private client(url: string, lane: number): RelayClient {
    const id = clientId(url, lane);
    let c = this.clients.get(id);
    if (c) return c;
    c = new RelayClient(url, this.secrets[lane], {
      onUp: () =>
        this.each(url, (peer, r) => {
          r.lanes.resend(lane);
          if (lane === 0) this.hooks.onReach(peer);
        }),
      onDown: () => lane === 0 && this.each(url, (peer) => this.hooks.onReach(peer)),
      onDatagram: (from, d) => this.onDatagram(lane, from, d),
      onGone: (key) => lane === 0 && this.onGone(key, url),
      note: (line) => this.hooks.note(lane ? `lane ${lane}: ${line}` : line),
    });
    this.clients.set(id, c);
    return c;
  }

  private onDatagram(lane: number, from: Uint8Array, d: Uint8Array) {
    const hit = this.byKey(from, lane);
    if (!hit) return;
    const [id, r] = hit;
    if (r.gone && lane === 0) {
      // Back on the relay (it reconnected).
      r.gone = false;
      this.hooks.onReach(id);
    }
    r.lanes.receive(lane, d);
  }

  private onGone(key: Uint8Array, url: string) {
    const hit = this.byKey(key, 0);
    this.hooks.note(`iroh relay: ${b64(key).slice(0, 8)} left ${url}`);
    if (!hit || hit[1].gone) return;
    hit[1].gone = true;
    this.hooks.onLost(hit[0]);
  }

  private each(url: string, f: (peerId: string, r: Remote) => void) {
    for (const [id, r] of this.remotes) if (r.url === url) f(id, r);
  }

  private byKey(key: Uint8Array, lane: number): [string, Remote] | undefined {
    for (const e of this.remotes) if (e[1].keys[lane] && equal(e[1].keys[lane], key)) return e;
  }
}

/**
 * A card's endpoint ids: its own, then those of its lanes, as many as both sides have (so both pick
 * the same number). One bad id and only the first lane is used.
 */
function keysOf(card: RelayCard): Uint8Array[] | undefined {
  const one = (id: unknown) => {
    if (typeof id !== 'string') return undefined;
    try {
      const k = unb64(id);
      return k.length === 32 ? k : undefined;
    } catch {
      return undefined;
    }
  };
  const first = one(card.id);
  if (!first) return undefined;
  const more = Array.isArray(card.lanes) ? card.lanes.slice(0, LANES - 1).map(one) : [];
  return more.every(Boolean) ? [first, ...(more as Uint8Array[])] : [first];
}

const clientId = (url: string, lane: number) => `${lane} ${url}`;
const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);
