import { ed25519 } from '@noble/curves/ed25519.js';
import { b64, unb64 } from '../../lib/crypto.ts';
import { RelayClient } from './relayClient.ts';
import { ReliableStream } from './reliable.ts';

/** Where a device listens on the iroh relay: its endpoint id for this session, and the relay. */
export interface RelayCard {
  id: string;
  url: string;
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

/** Bytes the WebSocket may hold before the streams wait for it to drain. */
const PACE_BYTES = 2 * 1024 * 1024;

interface Remote {
  key: Uint8Array;
  url: string;
  stream: ReliableStream;
  /** `connect` ran for it. */
  connected?: boolean;
  /** The relay said it left, and nothing came from it since. */
  gone?: boolean;
}

/**
 * The relay route through iroh relays, for devices the Worker can't relay to (item 70). Each room
 * session is one endpoint with a key made for it alone; it listens on the first relay in the list,
 * and reaches each device on the relay its card names. Nothing connects until a device needs it.
 * Every frame is sealed before it gets here: the relay sees two random ids and ciphertext.
 */
export class IrohRelays {
  private readonly secret = ed25519.utils.randomSecretKey();
  private readonly key = ed25519.getPublicKey(this.secret);
  private clients = new Map<string, RelayClient>();
  private remotes = new Map<string, Remote>();

  constructor(
    private readonly urls: string[],
    private readonly hooks: IrohRelayHooks,
  ) {}

  /** What to tell each device (sealed, through signaling). */
  get card(): RelayCard {
    return { id: b64(this.key), url: this.urls[0] };
  }

  /**
   * A device told us where it listens. Only a relay this app may reach (the CSP names the same list)
   * is taken. `connect` says whether to go there now; else that waits for `connect(peerId)`.
   */
  meet(peerId: string, card: RelayCard, connect: boolean) {
    let key: Uint8Array;
    try {
      key = unb64(card.id);
    } catch {
      return;
    }
    if (key.length !== 32 || !this.urls.includes(card.url)) {
      this.hooks.note(`iroh relay: ignored a card for ${card.url}`);
      return;
    }
    const was = this.remotes.get(peerId);
    // The same card again (signaling can say a message twice): the stream carries on untouched.
    // Starting it over would lose what is in flight, and the file it belonged to would arrive damaged.
    if (was && equal(was.key, key) && was.url === card.url) {
      if (connect) this.connect(peerId);
      return;
    }
    const stream = new ReliableStream(
      (d) => this.clients.get(card.url)?.send(key, d),
      (frame) => this.hooks.onFrame(peerId, frame),
      { canSend: () => (this.clients.get(card.url)?.backlog ?? 0) < PACE_BYTES },
    );
    this.remotes.set(peerId, { key, url: card.url, stream });
    // A new card: what the old stream had not delivered goes again on the new one, in order (the
    // receiver skips any part of it that did arrive).
    for (const m of was?.stream.takeUnacked() ?? []) stream.send(m);
    if (connect) this.connect(peerId);
  }

  /** Go to the relays this device needs: ours, to hear it, and its own, to reach it. */
  connect(peerId: string) {
    const r = this.remotes.get(peerId);
    if (!r || r.connected) return;
    r.connected = true;
    this.client(this.urls[0]);
    const c = this.client(r.url);
    if (c.up) this.hooks.onReach(peerId);
  }

  /** Can frames reach `peerId` this way now? */
  reaches(peerId: string) {
    const r = this.remotes.get(peerId);
    return !!r && !r.gone && !!this.clients.get(r.url)?.up;
  }

  send(peerId: string, frame: Uint8Array) {
    this.remotes.get(peerId)?.stream.send(frame);
  }

  /** Bytes for `peerId` not yet acknowledged, plus what the socket holds. */
  backlog(peerId: string) {
    const r = this.remotes.get(peerId);
    return r ? r.stream.backlog + (this.clients.get(r.url)?.backlog ?? 0) : 0;
  }

  forget(peerId: string) {
    this.remotes.get(peerId)?.stream.close();
    this.remotes.delete(peerId);
  }

  close() {
    for (const id of [...this.remotes.keys()]) this.forget(id);
    for (const c of this.clients.values()) c.close();
    this.clients.clear();
  }

  private client(url: string): RelayClient {
    let c = this.clients.get(url);
    if (c) return c;
    c = new RelayClient(url, this.secret, {
      onUp: () => this.each(url, (id, r) => (r.stream.resend(), this.hooks.onReach(id))),
      onDown: () => this.each(url, (id) => this.hooks.onReach(id)),
      onDatagram: (from, d) => this.onDatagram(from, d),
      onGone: (key) => this.onGone(key, url),
      note: (line) => this.hooks.note(line),
    });
    this.clients.set(url, c);
    return c;
  }

  private onDatagram(from: Uint8Array, d: Uint8Array) {
    const hit = this.byKey(from);
    if (!hit) return;
    const [id, r] = hit;
    if (r.gone) {
      // Back on the relay (it reconnected).
      r.gone = false;
      this.hooks.onReach(id);
    }
    r.stream.receive(d);
  }

  private onGone(key: Uint8Array, url: string) {
    const hit = this.byKey(key);
    this.hooks.note(`iroh relay: ${b64(key).slice(0, 8)} left ${url}`);
    if (!hit || hit[1].gone) return;
    hit[1].gone = true;
    this.hooks.onLost(hit[0]);
  }

  private each(url: string, f: (peerId: string, r: Remote) => void) {
    for (const [id, r] of this.remotes) if (r.url === url) f(id, r);
  }

  private byKey(key: Uint8Array): [string, Remote] | undefined {
    for (const e of this.remotes) if (equal(e[1].key, key)) return e;
  }
}

const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((x, i) => x === b[i]);
