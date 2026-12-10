import type { ServerMsg } from '@bloop/shared';
import { describe, expect, it } from 'vitest';
import { EXPIRE_MS, HEARTBEAT_MS, NO_ROOM_MS, DeviceRoom, type Envelope } from './room.ts';

/** Devices on one shared relay: every published envelope reaches everyone else, in order. */
function net() {
  const devices: Dev[] = [];
  const queue: { e: Envelope; pubkey: string }[] = [];
  let busy = false;
  let now = 1_000_000;
  const flush = () => {
    if (busy) return;
    busy = true;
    while (queue.length) {
      const { e, pubkey } = queue.shift()!;
      for (const d of devices) if (d.online && d.pubkey !== pubkey) d.room.receive(e, pubkey, now);
    }
    busy = false;
  };
  interface Dev {
    id: string;
    pubkey: string;
    online: boolean;
    room: DeviceRoom;
    got: ServerMsg[];
    sent: Envelope[];
    token(): string;
    last<T extends ServerMsg['t']>(t: T): Extract<ServerMsg, { t: T }> | undefined;
  }
  const join = (id: string, query: Record<string, string>, pubkey = `pk-${id}`): Dev => {
    const d: Dev = {
      id,
      pubkey,
      online: true,
      got: [],
      sent: [],
      room: undefined as unknown as DeviceRoom,
      token: () => d.last('host')!.token,
      last: (t) => d.got.filter((m) => m.t === t).at(-1) as never,
    };
    d.room = new DeviceRoom(id, {
      toApp: (m) => d.got.push(m),
      publish: (e) => {
        d.sent.push(e);
        if (d.online) queue.push({ e, pubkey: d.pubkey });
        flush();
      },
    });
    devices.push(d);
    d.room.start(query, now);
    return d;
  };
  return {
    join,
    devices,
    advance(ms: number) {
      now += ms;
      for (const d of devices) if (d.online) d.room.tick(now);
    },
  };
}

const types = (msgs: ServerMsg[]) => msgs.map((m) => m.t);

describe('DeviceRoom', () => {
  it('a newcomer waits for the host, who lets it in', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    expect(types(host.got)).toEqual(['host', 'lock', 'peers']);
    const b = n.join('B', { mode: 'join' });
    expect(types(b.got)).toEqual(['lock', 'peers', 'pending']);
    // Only the host hears of it, as someone waiting.
    expect(host.last('join')).toEqual({ t: 'join', id: 'B', pending: true });
    expect(b.last('join')).toBeUndefined();

    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    expect(b.last('approved')).toEqual({ t: 'approved', ids: [] });
  });

  it('members never hear of a newcomer until the host lets it in, then meet it', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    const c = n.join('C', { mode: 'join' });
    expect(b.last('join')).toBeUndefined();
    // A waiting device's handshake can reach only the host.
    c.room.client({ t: 'relay', to: 'B', data: { k: 'pake', m: 'x' } });
    expect(b.last('relay')).toBeUndefined();
    c.room.client({ t: 'relay', to: 'A', data: { k: 'pake', m: 'y' } });
    expect(host.last('relay')).toEqual({ t: 'relay', from: 'C', data: { k: 'pake', m: 'y' } });

    host.room.client({ t: 'approve', token: host.token(), id: 'C' });
    expect(c.last('approved')).toEqual({ t: 'approved', ids: ['B'] });
    expect(b.last('join')).toEqual({ t: 'join', id: 'C' });
    c.room.client({ t: 'relay', to: 'B', data: 1 });
    expect(b.last('relay')).toEqual({ t: 'relay', from: 'C', data: 1 });
  });

  it('Deny turns the newcomer away; nobody else ever hears of it', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const c = n.join('C', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'C' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'deny', token: host.token(), id: 'B' });
    expect(b.last('error')).toEqual({ t: 'error', code: 'denied' });
    expect(c.got.some((m) => 'id' in m && m.id === 'B')).toBe(false);
  });

  it('only the host token approves, denies or locks', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: 'wrong', id: 'B' });
    host.room.client({ t: 'lock', token: 'wrong', on: true });
    expect(b.last('approved')).toBeUndefined();
    expect(host.last('lock')).toEqual({ t: 'lock', on: false });
    // A member saying it is not the host can't refuse anyone either.
    b.room.client({ t: 'deny', token: host.token(), id: 'A' });
    expect(host.last('error')).toBeUndefined();
  });

  it('a locked room tells newcomers so; everyone hears the lock', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    host.room.client({ t: 'lock', token: host.token(), on: true });
    expect(host.last('lock')).toEqual({ t: 'lock', on: true });
    expect(b.last('lock')).toEqual({ t: 'lock', on: true });
    const c = n.join('C', { mode: 'join' });
    expect(c.last('error')).toEqual({ t: 'error', code: 'room-locked' });
    expect(host.got.some((m) => m.t === 'join' && m.id === 'C')).toBe(false);
  });

  it('a reported code guesser is kicked', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'bad', id: 'B' });
    expect(b.last('error')).toEqual({ t: 'error', code: 'kicked' });
  });

  it('goodbyes, heartbeats and silence', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    b.room.stop();
    expect(host.last('leave')).toEqual({ t: 'leave', id: 'B' });

    const c = n.join('C', { mode: 'join' });
    const before = c.sent.length;
    n.advance(HEARTBEAT_MS);
    expect(c.sent.slice(before).some((e) => e.m.t === 'hello')).toBe(true);
    // Heartbeats keep it here; once it goes quiet it is gone.
    n.advance(HEARTBEAT_MS);
    expect(host.got.some((m) => m.t === 'leave' && m.id === 'C')).toBe(false);
    c.online = false;
    n.advance(EXPIRE_MS + 1);
    expect(host.last('leave')).toEqual({ t: 'leave', id: 'C' });
  });

  it('a joiner nobody answers is told there is no such room', () => {
    const n = net();
    const b = n.join('B', { mode: 'join' });
    n.advance(NO_ROOM_MS);
    expect(b.last('error')).toEqual({ t: 'error', code: 'no-room' });
    const n2 = net();
    n2.join('A', { mode: 'create' });
    const c = n2.join('C', { mode: 'join' });
    n2.advance(NO_ROOM_MS);
    expect(c.last('error')).toBeUndefined();
  });

  it('the same device in a new session leaves and arrives again', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    b.online = false; // its goodbye is lost
    n.join('B', { mode: 'rejoin' }, 'pk-B2');
    const tail = host.got.slice(-2);
    expect(tail).toEqual([
      { t: 'leave', id: 'B' },
      { t: 'join', id: 'B' },
    ]);
  });

  it('the host keeps its token across a reconnect', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const token = host.token();
    host.room.start({ mode: 'rejoin', host: token }, 0);
    expect(host.token()).toBe(token);
  });
});
