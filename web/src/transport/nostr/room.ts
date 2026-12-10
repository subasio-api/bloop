import type { ClientMsg, ServerMsg } from '@bloop/shared';

/** Turned away by the host. */
type Refusal = 'denied' | 'kicked' | 'room-locked';

/** What travels, sealed, inside one Nostr event or tracker message. Without `to` it is for everyone. */
export type Wire =
  /** I am here: on arrival, and again every HEARTBEAT_MS. */
  | { t: 'hello' }
  /** Answer to a newcomer's hello: I am here too. */
  | { t: 'here' }
  | { t: 'bye' }
  /** A handshake message for one device (PAKE, or a sealed description or candidate). */
  | { t: 'relay'; data: unknown }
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

const canSee = (a: { host: boolean; approved: boolean }, b: { host: boolean; approved: boolean }) =>
  (a.approved && b.approved) || a.host || b.host;

const newToken = () =>
  Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) =>
    b.toString(16).padStart(2, '0'),
  ).join('');

/**
 * The room as the Worker ran it, kept by the devices themselves over Nostr relays or WebSocket
 * trackers (both sockets use it): who is here (hellos and heartbeats), who may see whom (the host lets
 * newcomers in), the lock, and handshake messages. The app gets the same `ServerMsg`s as from the
 * Worker. Pure logic: the socket feeds it sealed bodies and the clock. The host's word is trusted as
 * said here; item 65 makes the host enforce it.
 */
export class DeviceRoom {
  private host = false;
  private approved = false;
  private token?: string;
  private locked = false;
  private members = new Map<string, Member>();
  /** Host: devices it let in. Others: devices the host said are in. */
  private admitted = new Set<string>();
  private lastHello = 0;
  /** Joiners: when to give up waiting for anyone to answer. */
  private deadline?: number;
  private stopped = false;

  constructor(
    private readonly myId: string,
    private readonly out: RoomOut,
  ) {}

  private get me() {
    return { host: this.host, approved: this.approved };
  }

  /** Connected to the relays (again): say who we are and who is here. */
  start(query: Record<string, string>, now: number) {
    if (this.stopped) return;
    if (query.mode === 'create' || query.host) {
      this.host = this.approved = true;
      this.token ??= query.host ?? newToken();
      this.out.toApp({ t: 'host', token: this.token });
    }
    this.out.toApp({ t: 'lock', on: this.locked });
    const visible = [...this.members].filter(([, m]) => canSee(this.me, m));
    this.out.toApp({
      t: 'peers',
      ids: visible.map(([id]) => id),
      ...(this.host ? { pending: visible.filter(([, m]) => !m.approved).map(([id]) => id) } : {}),
    });
    if (!this.approved) this.out.toApp({ t: 'pending' });
    if (!this.host && this.deadline === undefined && visible.length === 0)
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
    if (this.deadline !== undefined && now >= this.deadline) {
      this.deadline = undefined;
      this.out.toApp({ t: 'error', code: 'no-room' });
    }
  }

  /** A message from the app, as it would have gone to the Worker. */
  client(m: ClientMsg) {
    if (this.stopped) return;
    const isHost = this.host && 'token' in m && m.token === this.token;
    switch (m.t) {
      case 'relay':
        return this.say({ t: 'relay', data: m.data }, undefined, m.to);
      case 'approve': {
        if (!isHost || this.admitted.has(m.id)) return;
        this.admitted.add(m.id);
        const who = this.members.get(m.id);
        if (who) who.approved = true;
        const others = [...this.members]
          .filter(([id, x]) => id !== m.id && x.approved && !x.host)
          .map(([id]) => id);
        this.say({ t: 'approved', ids: others }, undefined, m.id);
        return this.say({ t: 'admit', id: m.id });
      }
      case 'deny':
        if (!isHost || this.admitted.has(m.id)) return;
        this.members.delete(m.id);
        return this.say({ t: 'refuse', code: 'denied' }, undefined, m.id);
      case 'lock':
        if (!isHost) return;
        this.locked = m.on === true;
        this.out.toApp({ t: 'lock', on: this.locked });
        return this.say({ t: 'lock', on: this.locked });
      case 'bad':
        if (!this.approved || !this.members.has(m.id)) return;
        this.members.delete(m.id);
        return this.say({ t: 'refuse', code: 'kicked' }, undefined, m.id);
    }
  }

  /** An opened envelope from the event signed by `pubkey`. */
  receive(e: Envelope, pubkey: string, now: number) {
    if (this.stopped || e.f === this.myId || (e.to !== undefined && e.to !== this.myId)) return;
    const fromHost = e.h === 1;
    const them = {
      host: fromHost,
      approved: this.host
        ? fromHost || this.admitted.has(e.f)
        : e.a === 1 || this.admitted.has(e.f),
    };
    if (!canSee(this.me, them)) return;
    this.deadline = undefined;
    let known = this.members.get(e.f);
    // The same device in a new session (a reload whose goodbye got lost): it left and came back.
    if (known?.pubkey && known.pubkey !== pubkey) {
      this.drop(e.f);
      known = undefined;
    }
    if (!known) {
      if (this.host && !them.approved && this.locked) {
        return this.say({ t: 'refuse', code: 'room-locked' }, undefined, e.f);
      }
      this.members.set(e.f, { ...them, seen: now, pubkey });
      // Whoever was here first starts the handshake, as with the Worker's "join".
      if (e.m.t === 'hello') {
        this.out.toApp({
          t: 'join',
          id: e.f,
          ...(this.host && !them.approved ? { pending: true } : {}),
        });
        this.say({ t: 'here' }, undefined, e.f);
      }
    } else {
      known.seen = now;
      known.approved = them.approved;
      // Met through the host's "admit": this is the first we hear from it.
      known.pubkey ||= pubkey;
    }
    this.onWire(e.f, e.m, fromHost, now);
  }

  private onWire(from: string, m: Wire, fromHost: boolean, now: number) {
    switch (m.t) {
      case 'bye':
        return this.drop(from);
      case 'relay':
        return this.out.toApp({ t: 'relay', from, data: m.data });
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

  private drop(id: string) {
    if (!this.members.delete(id)) return;
    this.out.toApp({ t: 'leave', id });
  }

  private say(m: Wire, now?: number, to?: string) {
    if (this.stopped) return;
    if (now !== undefined && m.t === 'hello') this.lastHello = now;
    this.out.publish({
      f: this.myId,
      ...(to !== undefined ? { to } : {}),
      ...(this.host ? { h: 1 as const } : {}),
      ...(this.approved ? { a: 1 as const } : {}),
      m,
    });
  }
}
