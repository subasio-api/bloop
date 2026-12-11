import type { ClientMsg, ServerMsg } from '@bloop/shared';
import { canSee } from './hostRules.ts';
import { Keeper, type HostMemory, type Refusal } from './keeper.ts';

/** What travels, sealed, inside one Nostr event. Without `to` it is for everyone. */
export type Wire =
  /** I am here: on arrival, and again every HEARTBEAT_MS. */
  | { t: 'hello' }
  /** Answer to a newcomer's hello: I am here too. */
  | { t: 'here' }
  | { t: 'bye' }
  /** A handshake message for one device (PAKE, or a sealed description or candidate). */
  | { t: 'relay'; data: unknown }
  /** Member to host: this device failed the code check. */
  | { t: 'bad'; id: string }
  /** Host to a newcomer: you are in; these are the others. */
  | { t: 'approved'; ids: string[] }
  /** Host to everyone: this device is in. */
  | { t: 'admit'; id: string }
  /** Host to one device: you can't be here. */
  | { t: 'refuse'; code: Refusal }
  | { t: 'lock'; on: boolean };

/** One event's body: who sent it, to whom, what the sender says it is (`h` host, `a` let in). */
export interface Envelope {
  f: string;
  to?: string;
  h?: 1;
  a?: 1;
  m: Wire;
}

export interface RoomOut {
  /** A message for the app, as the Worker would have sent it. */
  toApp(m: ServerMsg): void;
  /** An envelope to seal and publish. */
  publish(e: Envelope): void;
  /** Host: the third wrong code since the last change: the room's spoken words must change now. */
  wordsChanged?(): void;
}

export const HEARTBEAT_MS = 15_000;
/** Not heard from for this long: gone. */
export const EXPIRE_MS = 50_000;
/** A joiner that hears from nobody for this long is told there is no such room. */
export const NO_ROOM_MS = 12_000;

interface Member {
  host: boolean;
  approved: boolean;
  seen: number;
  pubkey: string;
}

/**
 * The room as the Worker ran it, kept by the devices themselves over Nostr relays: who is here (hellos and heartbeats), who may see whom, and
 * handshake messages. The app gets the same `ServerMsg`s as from the Worker. Pure logic: the socket
 * feeds it opened bodies and the clock.
 *
 * The host enforces the Worker's rules (`Keeper`). The others believe only the host: the first device
 * that answers as one, until it leaves, and only the devices it let in.
 */
export class DeviceRoom {
  private keeper?: Keeper;
  private approved = false;
  private locked = false;
  private members = new Map<string, Member>();
  /** Not the host: devices the host said are in. */
  private admitted = new Set<string>();
  /** Not the host: whom we take as the host. */
  private hostId?: string;
  private lastHello = 0;
  /** Joiners: when to give up waiting for anyone to answer. */
  private deadline?: number;
  private stopped = false;

  constructor(
    private readonly myId: string,
    private readonly out: RoomOut,
    /** Where a host keeps its room across reloads (asked for only once the room's keys exist). */
    private readonly memory: () => HostMemory,
  ) {}

  /** This device keeps the room's door. */
  get isHost() {
    return !!this.keeper;
  }

  private get me() {
    return { host: !!this.keeper, approved: this.approved };
  }

  /** Connected to the relays (again): say who we are and who is here. */
  start(query: Record<string, string>, now: number) {
    if (this.stopped) return;
    if (!this.keeper && query.mode === 'create') this.keeper = Keeper.create(this.memory(), now);
    else if (!this.keeper && query.host) this.keeper = Keeper.resume(query.host, this.memory());
    if (this.keeper) {
      this.approved = true;
      this.locked = this.keeper.isLocked;
      this.out.toApp({ t: 'host', token: this.keeper.token });
    }
    this.out.toApp({ t: 'lock', on: this.locked });
    const visible = [...this.members].filter(([, m]) => canSee(this.me, m));
    this.out.toApp({
      t: 'peers',
      ids: visible.map(([id]) => id),
      ...(this.keeper ? { pending: visible.filter(([, m]) => !m.approved).map(([id]) => id) } : {}),
    });
    if (!this.approved) this.out.toApp({ t: 'pending' });
    // A 1-on-1 (`wait`): the other side makes the room when it opens it, so there is no "no such room".
    if (!this.keeper && query.wait !== '1' && this.deadline === undefined && visible.length === 0)
      this.deadline = now + NO_ROOM_MS;
    this.say({ t: 'hello' }, now);
  }

  /** Leaving: tell the others now rather than let them wait for the heartbeat to stop. */
  stop() {
    if (this.stopped) return;
    this.say({ t: 'bye' }, 0);
    this.stopped = true;
  }

  /** Heartbeat, expiry and the no-room wait. Call every few seconds. */
  tick(now: number) {
    if (this.stopped) return;
    if (now - this.lastHello >= HEARTBEAT_MS) this.say({ t: 'hello' }, now);
    for (const [id, m] of this.members) if (now - m.seen > EXPIRE_MS) this.drop(id);
    this.keeper?.tick(now);
    if (this.deadline !== undefined && now >= this.deadline) {
      this.deadline = undefined;
      this.out.toApp({ t: 'error', code: 'no-room' });
    }
  }

  /** Host: may it answer someone (signing key `sender`) asking for the room's secret by its spoken code? */
  mayAnswer(sender: string, now: number): boolean {
    return !this.stopped && !!this.keeper?.mayAnswer(sender, now);
  }

  /** Host: until when spoken joins are paused, if they are. */
  spokenPausedUntil(now: number): number | undefined {
    return this.keeper?.spokenPausedUntil(now);
  }

  /** A message from the app, as it would have gone to the Worker. */
  client(m: ClientMsg, now = Date.now()) {
    if (this.stopped) return;
    const k = this.keeper;
    const owner = !!k && 'token' in m && k.owns(m.token);
    switch (m.t) {
      case 'relay':
        return this.say({ t: 'relay', data: m.data }, undefined, m.to);
      case 'approve':
        if (owner && this.members.has(m.id) && k!.approve(m.id)) this.letIn(m.id);
        return;
      case 'deny':
        if (!owner || k!.isApproved(m.id)) return;
        return this.refuse(m.id, 'denied');
      case 'lock':
        if (!owner) return;
        this.locked = m.on === true;
        k!.setLocked(this.locked);
        this.out.toApp({ t: 'lock', on: this.locked });
        return this.say({ t: 'lock', on: this.locked });
      case 'bad':
        if (k) return this.kick(m.id, now);
        if (this.approved && this.hostId) this.say({ t: 'bad', id: m.id }, undefined, this.hostId);
    }
  }

  /** An opened envelope from the event signed by `pubkey`. */
  receive(e: Envelope, pubkey: string, now: number) {
    if (this.stopped || e.f === this.myId || (e.to !== undefined && e.to !== this.myId)) return;
    let known = this.members.get(e.f);
    // The same device in a new session (a reload whose goodbye got lost): it left and came back.
    const back = !!known?.pubkey && known.pubkey !== pubkey;
    if (back) {
      this.drop(e.f);
      known = undefined;
    }
    // Others take as the host the first device that answers as one, until it leaves.
    if (!this.keeper && e.h === 1 && this.hostId === undefined) this.hostId = e.f;
    const fromHost = !this.keeper && e.f === this.hostId;
    const them = {
      host: fromHost,
      approved: this.keeper ? this.keeper.isApproved(e.f) : fromHost || this.admitted.has(e.f),
    };
    if (!canSee(this.me, them)) return;
    this.deadline = undefined;
    // A device the host hasn't let in comes to the door with a hello before anything else, or with the "here"
    // that answers the host's own hello (it was waiting before the host came), so it needn't wait a heartbeat.
    const knock = e.m.t === 'hello' || (!!this.keeper && !them.approved && e.m.t === 'here');
    if (!known && this.keeper && !them.approved && !knock) return;
    if (!known) {
      const refusal = this.keeper?.arrival(e.f, pubkey, this.members.size, now);
      if (refusal) return this.say({ t: 'refuse', code: refusal }, undefined, e.f);
      this.members.set(e.f, { ...them, seen: now, pubkey });
      // One the host's "approved" listed is no newcomer: we went to meet it then. Its heartbeat can be
      // the first we hear of it (relays keep no order between senders), and taking it as an arrival
      // would start the handshake under way over, and count it a newcomer with a wrong code (item 9).
      const listed = !back && this.admitted.has(e.f);
      if (knock && !listed) this.arrived(e.f, them.approved, e.a === 1);
      // A reloaded host meets its members by their answers: they are in, as the Worker's "peers" said.
      else if (this.keeper) this.out.toApp({ t: 'join', id: e.f });
    } else {
      known.seen = now;
      known.approved = them.approved;
      // Met through the host's "admit": this is the first we hear from it.
      known.pubkey ||= pubkey;
    }
    this.onWire(e.f, e.m, fromHost, now);
  }

  /** Someone new said hello: whoever was here first starts the handshake, as with the Worker's "join". */
  private arrived(id: string, approved: boolean, saysApproved: boolean) {
    this.out.toApp({ t: 'join', id, ...(this.keeper && !approved ? { pending: true } : {}) });
    this.say({ t: 'here' }, undefined, id);
    // Let in before and back after a reload: it doesn't know yet, so tell it again.
    if (this.keeper && approved && !saysApproved)
      this.say({ t: 'approved', ids: this.othersThan(id) }, undefined, id);
  }

  private onWire(from: string, m: Wire, fromHost: boolean, now: number) {
    switch (m.t) {
      case 'bye':
        return this.drop(from);
      case 'relay':
        return this.out.toApp({ t: 'relay', from, data: m.data });
      case 'bad':
        // A member's report counts only at the host, and only from someone it let in.
        if (this.keeper?.isApproved(from)) this.kick(m.id, now);
        return;
    }
    if (!fromHost) return;
    switch (m.t) {
      case 'approved':
        if (this.approved) return;
        this.approved = true;
        for (const id of m.ids) this.admitted.add(id);
        this.out.toApp({ t: 'approved', ids: m.ids.filter((id) => id !== this.myId) });
        return;
      case 'admit':
        if (m.id === this.myId || this.admitted.has(m.id)) return;
        this.admitted.add(m.id);
        if (!this.approved || this.members.has(m.id)) return;
        this.members.set(m.id, { host: false, approved: true, seen: now, pubkey: '' });
        return this.out.toApp({ t: 'join', id: m.id });
      case 'refuse':
        this.out.toApp({ t: 'error', code: m.code });
        return this.stop();
      case 'lock':
        this.locked = m.on === true;
        return this.out.toApp({ t: 'lock', on: this.locked });
    }
  }

  /** Host: the newcomer meets the others, and they meet it. */
  private letIn(id: string) {
    const who = this.members.get(id);
    if (who) who.approved = true;
    this.say({ t: 'approved', ids: this.othersThan(id) }, undefined, id);
    this.say({ t: 'admit', id });
  }

  /** Host: everyone let in, besides the host and `id`. */
  private othersThan(id: string) {
    return [...this.members].filter(([x, m]) => x !== id && m.approved).map(([x]) => x);
  }

  /** Host: a wrong code from `id` is counted (the third changes the spoken words), and it is sent away. */
  private kick(id: string, now: number) {
    if (!this.members.has(id)) return;
    if (this.keeper!.wrongCode(now)) this.out.wordsChanged?.();
    this.refuse(id, 'kicked');
  }

  private refuse(id: string, code: Refusal) {
    this.members.delete(id);
    this.say({ t: 'refuse', code }, undefined, id);
  }

  private drop(id: string) {
    if (!this.members.delete(id)) return;
    if (id === this.hostId) this.hostId = undefined;
    this.out.toApp({ t: 'leave', id });
  }

  /**
   * The envelope this device would publish now. The socket seals a goodbye ahead of time with it, so a
   * page that closes can still send one: sealing is async, and a closing page doesn't wait.
   */
  envelope(m: Wire, to?: string): Envelope {
    return {
      f: this.myId,
      ...(to !== undefined ? { to } : {}),
      ...(this.keeper ? { h: 1 as const } : {}),
      ...(this.approved ? { a: 1 as const } : {}),
      m,
    };
  }

  /** Back after the page was hidden and its goodbye went out (the back/forward cache): hello again. */
  greet(now: number) {
    this.say({ t: 'hello' }, now);
  }

  private say(m: Wire, now?: number, to?: string) {
    if (this.stopped) return;
    if (now !== undefined && m.t === 'hello') this.lastHello = now;
    this.out.publish(this.envelope(m, to));
  }
}
