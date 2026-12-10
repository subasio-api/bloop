import { MAX_FAILS, type ClientMsg } from '@bloop/shared';
import { fullName } from '../lib/people.ts';
import { bloop } from '../lib/sound.ts';
import { alertMe } from '../room/alert.ts';
import { patch, patchPeer, useBloop } from '../store.ts';
import type { Ctrl } from './ctrl.ts';
import type { Peer } from './peer.ts';

/** What the door needs from the room session (implemented by `Mesh`). */
export interface DoorHost {
  note(line: string): void;
  signal(m: ClientMsg): void;
  peer(id: string): Peer | undefined;
  /** Every connection, as a copy that is safe to change the room while walking. */
  peers(): Peer[];
  gone(p: Peer, retry?: boolean): unknown;
  /** Tell the device we are leaving it, then close. */
  hangUp(p: Peer, why: 'rejected'): void;
  onCtrl(p: Peer, m: Ctrl): Promise<unknown>;
  /** This device can't stay in the room. */
  fail(error: 'wrong-code'): void;
}

/**
 * Who gets into the room: the host's Allow and Deny, a joiner waiting for them, the knock and the
 * join sound, devices turned away or rejected for a wrong safety code, and code guessers.
 */
export class Door {
  /** Set once the server confirms this device made the room: lets it approve and lock. */
  hostToken?: string;
  /** Joiners only: true until the host says yes. */
  private waitingIn = false;
  /** Host only: devices still waiting to be let in. */
  private pending = new Set<string>();
  /** Peers that arrived after us: if they fail the code check, we report them. */
  private newcomers = new Set<string>();
  /** Newcomers whose arrival already made its sound. */
  private announced = new Set<string>();
  /** Signaling ids turned away, or whose safety code the person said didn't match: never reconnect to them. */
  private blocked = new Set<string>();
  /** Wrong codes from newcomers. */
  private fails = 0;
  /**
   * A 1-on-1: the identity key of the one contact this room is for. Both devices make the room, so each lets
   * the other in by itself (the handshake proved the key) and turns any other device away.
   */
  only?: string;

  constructor(private readonly host: DoorHost) {}

  /** Are we waiting for the host to let us in? */
  get waiting() {
    return this.waitingIn;
  }

  /** Someone kept guessing codes: stop letting new devices in. */
  get shut() {
    return this.fails >= MAX_FAILS;
  }

  isBlocked(id: string) {
    return this.blocked.has(id);
  }

  /** The server confirmed this device made the room. */
  setHost(token: string) {
    this.hostToken = token;
  }

  /** Devices the server says are already waiting at the door. */
  stillWaiting(ids: string[]) {
    for (const id of ids) this.pending.add(id);
  }

  /** The server says we must wait for the host. */
  waitForHost() {
    this.waitingIn = true;
    patch({ waiting: true });
  }

  /** The host let us in: everyone held so far is released. */
  letIn() {
    this.waitingIn = false;
    patch({ waiting: false });
    for (const p of this.host.peers()) if (p.held) this.release(p);
  }

  /** A device arrived after us. False if it was turned away before. */
  arrived(id: string, pending?: boolean): boolean {
    if (this.blocked.has(id)) return false;
    this.newcomers.add(id);
    if (pending) this.pending.add(id);
    return true;
  }

  /** A device left the room: it no longer waits at the door. */
  left(id: string) {
    this.pending.delete(id);
    this.dropRequest(id);
  }

  /** Is this connection on hold: we are waiting to be let in, or it is waiting for us (the host)? */
  holds(p: Peer): boolean {
    return this.waitingIn || this.pending.has(p.id);
  }

  /** Called once a held device has proved who it is: the host sees it as a request; a joiner just waits. */
  hold(p: Peer) {
    p.note(this.waitingIn ? 'held: we are waiting to be let in' : 'held: asking the host to allow');
    p.held = true;
    patchPeer(p.id, { held: true });
    const d = p.device!;
    if (this.waitingIn) return patch({ hostName: d.owner ?? d.name });
    if (this.only !== undefined) return d.key === this.only ? this.allow(p.id) : this.deny(p.id);
    this.knock(p);
    patch((s) => ({
      joinRequests: [
        ...s.joinRequests.filter((r) => r.id !== p.id),
        { id: p.id, key: d.key, name: fullName(d), kind: d.kind },
      ],
    }));
    // Test-only: dev builds can be told to say yes to everyone, so tests that aren't about approval stay short.
    if (import.meta.env.DEV && localStorage.getItem('bloop-test-autoallow') === '1')
      this.allow(p.id);
  }

  /**
   * A message from a held device. The host's first messages can beat the server's "you're in": a
   * joiner keeps them. A host ignores everything from a device it hasn't let in. True if held.
   */
  defer(p: Peer, m: Ctrl): boolean {
    if (!p.held) return false;
    if (this.waitingIn && p.deferred.length < 100) p.deferred.push(m);
    return true;
  }

  /** Someone new arrived (not the people already here when we came in): one soft bloop. */
  announce(p: Peer) {
    if (!this.newcomers.has(p.id) || this.announced.has(p.id)) return;
    this.announced.add(p.id);
    bloop('join');
  }

  /** Host only: let a waiting device in. */
  allow(id: string) {
    if (!this.hostToken || !this.pending.has(id)) return;
    this.pending.delete(id);
    this.host.note(`host allowed ${id.slice(0, 8)}`);
    this.dropRequest(id);
    this.host.signal({ t: 'approve', token: this.hostToken, id });
    const p = this.host.peer(id);
    if (p) this.release(p);
  }

  /** Host only: turn a waiting device away. It is disconnected and never meets the others. */
  deny(id: string) {
    if (!this.hostToken || !this.pending.has(id)) return;
    this.pending.delete(id);
    this.blocked.add(id);
    this.dropRequest(id);
    this.host.signal({ t: 'deny', token: this.hostToken, id });
    const p = this.host.peer(id);
    if (p) this.host.gone(p, false);
  }

  /** Host only: stop (or resume) letting new devices into the room. */
  setLocked(on: boolean) {
    if (this.hostToken) this.host.signal({ t: 'lock', token: this.hostToken, on });
  }

  /** The person says this device's safety code doesn't match: disconnect it now and don't talk to it again. */
  reject(deviceKey: string) {
    const name = useBloop.getState().known[deviceKey]?.name ?? 'That device';
    for (const p of this.host.peers()) {
      if (p.device?.key !== deviceKey) continue;
      this.blocked.add(p.id);
      this.host.hangUp(p, 'rejected');
    }
    patch((s) => ({
      verified: s.verified.filter((k) => k !== deviceKey),
      warning: `The safety codes didn’t match, so ${name} was disconnected. Someone may be listening in. Make a new room and share the code another way.`,
    }));
  }

  /** The code check failed: a newcomer is reported and dropped; otherwise we are the ones with the wrong code. */
  wrongCode(p: Peer) {
    if (this.newcomers.has(p.id)) {
      this.fails++;
      this.host.signal({ t: 'bad', id: p.id });
      this.host.gone(p, false);
    } else {
      this.host.fail('wrong-code');
    }
  }

  /** Someone is at the door: one bloop, and a notification if the host is looking elsewhere. */
  private knock(p: Peer) {
    if (this.announced.has(p.id)) return;
    this.announced.add(p.id);
    bloop('join');
    alertMe('door', p.device!);
  }

  /** The held connection is cleared to go: it now looks and behaves like any other device. */
  private release(p: Peer) {
    if (!p.held) return;
    p.held = false;
    patchPeer(p.id, { held: false });
    p.finishHi();
    for (const m of p.deferred.splice(0)) void this.host.onCtrl(p, m);
  }

  private dropRequest(id: string) {
    patch((s) => ({ joinRequests: s.joinRequests.filter((r) => r.id !== id) }));
  }
}
