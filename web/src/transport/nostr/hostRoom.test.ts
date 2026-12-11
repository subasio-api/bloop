import { MAX_FAILS, MAX_PEERS } from '@bloop/shared';
import { describe, expect, it } from 'vitest';
import { memoryHostMemory, net } from './roomTestNet.ts';

// The Worker's rules, enforced by the host itself (item 65): guesses, size, lock, rate, and the
// room kept across the host's reloads; and the others believing only the host.

describe('the host keeps the rules', () => {
  it('three wrong codes change the spoken words, and never lock the room', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const member = n.join('M', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'M' });
    for (let i = 0; i < MAX_FAILS; i++) {
      expect(n.changes).toBe(0);
      n.join(`G${i}`, { mode: 'join' });
      // A member's report goes to the host, which counts it and sends the guesser away.
      member.room.client({ t: 'bad', id: `G${i}` });
      expect(n.devices.at(-1)!.last('error')).toEqual({ t: 'error', code: 'kicked' });
    }
    expect(n.changes).toBe(1);
    expect(host.room.spokenPausedUntil(n.now())).toBeUndefined();
    const late = n.join('Z', { mode: 'join' });
    expect(late.last('error')).toBeUndefined();
    expect(host.got.some((m) => m.t === 'join' && m.id === 'Z')).toBe(true);
  });

  it('three word changes in ten minutes pause spoken joins until ten minutes after the first', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const start = n.now();
    for (let i = 0; i < MAX_FAILS * 3; i++) {
      n.join(`G${i}`, { mode: 'join' });
      host.room.client({ t: 'bad', id: `G${i}` }, n.now());
      n.advance(60_000);
    }
    expect(n.changes).toBe(3);
    const until = host.room.spokenPausedUntil(n.now());
    expect(until).toBeGreaterThan(n.now());
    // The lobby gets no answer while paused; links (the secret) still join.
    expect(host.room.mayAnswer('someone', n.now())).toBe(false);
    expect(n.join('L', { mode: 'join' }).last('error')).toBeUndefined();
    n.advance(until! - n.now());
    expect(host.room.spokenPausedUntil(n.now())).toBeUndefined();
    expect(host.room.mayAnswer('someone', n.now())).toBe(true);
    expect(until).toBe(start + 2 * 60_000 + 10 * 60_000);
  });

  it('a waiting device can not report anyone', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const m = n.join('M', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'M' });
    const w = n.join('W', { mode: 'join' });
    w.room.client({ t: 'bad', id: 'M' });
    expect(m.last('error')).toBeUndefined();
  });

  it(`a room holds at most ${MAX_PEERS}`, () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    for (let i = 1; i < MAX_PEERS; i++) n.join(`D${i}`, { mode: 'join' });
    expect(n.devices.slice(1).every((d) => !d.last('error'))).toBe(true);
    const extra = n.join('X', { mode: 'join' });
    expect(extra.last('error')).toEqual({ t: 'error', code: 'full' });
    expect(host.got.some((m) => m.t === 'join' && m.id === 'X')).toBe(false);
  });

  it('one key may knock five times a minute', () => {
    const n = net();
    n.join('A', { mode: 'create' });
    for (let i = 0; i < 5; i++) {
      const d = n.join(`K${i}`, { mode: 'join' }, 'same-key');
      expect(d.last('error')).toBeUndefined();
      d.room.stop();
    }
    expect(n.join('K5', { mode: 'join' }, 'same-key').last('error')).toEqual({
      t: 'error',
      code: 'rate-limited',
    });
    expect(n.join('K6', { mode: 'join' }, 'other-key').last('error')).toBeUndefined();
  });

  it('a reloaded host keeps its room: who it let in, and the lock', () => {
    const n = net();
    const memory = memoryHostMemory();
    const host = n.join('A', { mode: 'create' }, 'pk-A', memory);
    const token = host.token();
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token, id: 'B' });
    host.room.client({ t: 'lock', token, on: true });
    host.room.stop();
    host.online = false;

    const again = n.join('A', { mode: 'rejoin', host: token }, 'pk-A2', memory);
    expect(again.token()).toBe(token);
    expect(again.last('lock')).toEqual({ t: 'lock', on: true });
    // B was let in before: it is met as a member, not asked about again.
    b.room.tick(10_000_000);
    expect(again.got.some((m) => m.t === 'join' && m.id === 'B' && !m.pending)).toBe(true);
    expect(n.join('C', { mode: 'join' }).last('error')).toEqual({
      t: 'error',
      code: 'room-locked',
    });
  });

  it('a token this device did not make for this room is not the host', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const other = n.join('B', { mode: 'rejoin', host: 'made-up-token-000000000' });
    expect(other.last('host')).toBeUndefined();
    expect(other.last('pending')).toBeDefined();
    expect(host.last('join')).toEqual({ t: 'join', id: 'B', pending: true });
  });
});

describe('the others believe only the host', () => {
  it('a second device saying it is the host is not believed', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    n.inject({ f: 'F', to: 'B', h: 1, m: { t: 'refuse', code: 'denied' } }, 'pk-F');
    n.inject({ f: 'F', h: 1, m: { t: 'admit', id: 'F2' } }, 'pk-F');
    n.inject({ f: 'F', h: 1, m: { t: 'lock', on: true } }, 'pk-F');
    expect(b.last('error')).toBeUndefined();
    expect(b.got.some((m) => m.t === 'join' && m.id === 'F2')).toBe(false);
    expect(b.last('lock')).toEqual({ t: 'lock', on: false });
  });

  it('saying it was let in is not enough', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    const b = n.join('B', { mode: 'join' });
    host.room.client({ t: 'approve', token: host.token(), id: 'B' });
    n.inject({ f: 'F', a: 1, m: { t: 'hello' } }, 'pk-F');
    n.inject({ f: 'F', to: 'B', a: 1, m: { t: 'relay', data: 'x' } }, 'pk-F');
    expect(b.got.some((m) => 'id' in m && m.id === 'F')).toBe(false);
    expect(b.last('relay')).toBeUndefined();
    // The host hears of it only as someone at the door.
    expect(host.last('join')).toEqual({ t: 'join', id: 'F', pending: true });
  });

  it('the host takes nothing but a hello from a device it has not met', () => {
    const n = net();
    const host = n.join('A', { mode: 'create' });
    n.inject({ f: 'F', to: 'A', m: { t: 'relay', data: { k: 'pake' } } }, 'pk-F');
    expect(host.last('relay')).toBeUndefined();
    expect(host.last('join')).toBeUndefined();
  });
});
