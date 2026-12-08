import { effectiveExcluded } from '../lib/people.ts';
import { patch, patchPeer, removePeer, useBloop } from '../store.ts';
import { Peer } from './peer.ts';
import type { PeerHost } from './peerHost.ts';

/**
 * The connections in a room, by signaling id, and which devices the server says are here. Starts,
 * restarts and closes connections, and answers who we may talk to.
 */
export class Roster {
  private peers = new Map<string, Peer>();
  private present = new Set<string>();

  constructor(
    private readonly host: PeerHost,
    /** A connection to this device closed for good. */
    private readonly lost: (key: string) => void,
  ) {}

  /** Is this device still in the room, as far as the server knows? */
  here(id: string) {
    return this.present.has(id);
  }

  get(id: string) {
    return this.peers.get(id);
  }

  /** Every connection, as a copy that is safe to change the room while walking. */
  all(): Peer[] {
    return [...this.peers.values()];
  }

  /** Start (or start over) the connection to a device. */
  connect(id: string): Peer {
    this.present.add(id);
    this.peers.get(id)?.close();
    const p = new Peer(this.host, id);
    this.peers.set(id, p);
    patchPeer(id, {
      state: 'verifying',
      since: Date.now(),
      stalled: false,
      device: undefined,
      via: undefined,
      code: undefined,
    });
    return p;
  }

  /** The server's list of who is here (on joining, and after the signaling connection comes back). */
  sync(ids: string[]) {
    // After a dropped signaling connection a direct link may still be working: leave those alone.
    for (const p of this.all()) if (!ids.includes(p.id) && !p.direct) this.gone(p, false);
    for (const id of ids) {
      if (this.peers.get(id)?.direct) this.present.add(id);
      else this.connect(id);
    }
  }

  /** The server says this device left. Returns its connection, if any. */
  left(id: string): Peer | undefined {
    this.present.delete(id);
    return this.peers.get(id);
  }

  gone(p: Peer, retry = true) {
    if (p.closed) return;
    p.note(retry ? 'dropped' : 'dropped for good');
    p.close();
    if (this.peers.get(p.id) === p) this.peers.delete(p.id);
    removePeer(p.id);
    if (p.device) this.lost(p.device.key);
    // Only one side restarts, so the two never race each other's handshakes.
    if (
      retry &&
      !this.host.offline &&
      p.initiator &&
      this.present.has(p.id) &&
      useBloop.getState().status !== 'error'
    ) {
      setTimeout(() => {
        if (!this.peers.has(p.id) && this.present.has(p.id)) this.connect(p.id);
      }, 1000);
    }
  }

  /** Tell the other side we are leaving it, take it off the screen, then close. */
  hangUp(p: Peer, why: 'direct-only' | 'rejected') {
    p.send({ t: 'bye', why });
    p.mute();
    removePeer(p.id);
    // Give the goodbye a moment to leave before the connection closes.
    setTimeout(() => this.gone(p, false), 300);
  }

  /** "Direct only" was just switched on: hang up on every device reached through the relay. */
  dropRelayed() {
    const views = useBloop.getState().peers;
    for (const p of this.all()) {
      if (views[p.id]?.via !== 'relay') continue;
      patch({
        warning:
          '“Direct only” is on, so bloop disconnected a device it could only reach through a relay.',
      });
      this.hangUp(p, 'direct-only');
    }
  }

  /** The route setting changed: every connection picks its route again. */
  reroute() {
    // A device we are hanging up on keeps its route until the goodbye has left.
    for (const p of this.peers.values()) if (!p.leaving) p.link.update();
  }

  /** The same device came back under a new signaling id: drop its old, dead connection (a ghost). */
  dropGhosts(p: Peer) {
    for (const o of this.all()) {
      if (o === p || o.device?.key !== p.device!.key) continue;
      if (!this.present.has(o.id) || !o.up) this.gone(o, false);
    }
  }

  /** The person pressed Retry on a device that wouldn't connect: start that handshake over. */
  retry(id: string) {
    if (this.present.has(id)) this.connect(id);
  }

  /** Test hook: drop connections (one, or all) as if the network failed, then start over. */
  drop(id?: string) {
    for (const p of this.all()) {
      if (id && p.id !== id) continue;
      this.gone(p, false);
      setTimeout(() => this.present.has(p.id) && this.connect(p.id), 1000);
    }
  }

  /** Test hook: every direct link dies, and the sessions have to carry on over the relay. */
  cutDirect() {
    for (const p of this.peers.values()) p.cutDirect();
  }

  closeAll() {
    for (const p of this.peers.values()) p.close();
    this.peers.clear();
  }

  /** Peers we may talk to: connected, and not a device whose key changed since it was verified. */
  connected(): Peer[] {
    const { keyChanged } = useBloop.getState();
    return this.all().filter((p) => p.connected && !p.held && !keyChanged[p.device!.key]);
  }

  peerFor(key: string) {
    return this.connected().find((p) => p.device!.key === key);
  }

  /** The devices a send goes to when nobody is picked: everyone here but those left out. */
  targets(): string[] {
    const present = [...new Set(this.connected().map((p) => p.device!.key))];
    const excluded = effectiveExcluded(present, useBloop.getState().excluded);
    return present.filter((k) => !excluded.includes(k));
  }
}
