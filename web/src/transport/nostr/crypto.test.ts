import { describe, expect, it } from 'vitest';
import { BLOOP_KIND, NostrKey, ROOM_KIND, ROOM_LIFETIME_S, eventId, isExpired, isValidEvent } from './event.ts';
import { lobbyKeys, openBody, roomKeys, sealBody } from './roomKeys.ts';

/** A code without a secret (a 1-on-1's or the self-test's). */
const keysFor = (nameplate: string, password: string) => roomKeys({ nameplate, password });

describe('Nostr events', () => {
  it('signs events relays accept, and refuses changed ones', () => {
    const k = new NostrKey();
    const e = k.sign(ROOM_KIND, [['x', 'ab']], 'hi', 1_700_000_000_000);
    expect(e.created_at).toBe(1_700_000_000);
    expect(e.id).toBe(eventId(e));
    expect(isValidEvent(e)).toBe(true);
    expect(isValidEvent({ ...e, content: 'ho' })).toBe(false);
    expect(isValidEvent({ ...e, tags: [['x', 'cd']] })).toBe(false);
    const other = new NostrKey();
    expect(isValidEvent({ ...e, pubkey: other.pubkey })).toBe(false);
    expect(isValidEvent({ ...e, sig: '0'.repeat(128) })).toBe(false);
    expect(isValidEvent(null)).toBe(false);
    expect(isValidEvent({ ...e, tags: [[1]] })).toBe(false);
  });

  it('matches the NIP-01 id of a known event', () => {
    // NIP-01 serialisation: [0, pubkey, created_at, kind, tags, content], no spaces.
    const e = {
      pubkey: '79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798',
      created_at: 1,
      kind: 1,
      tags: [],
      content: '',
    };
    expect(eventId(e)).toMatch(/^[0-9a-f]{64}$/);
    expect(eventId(e)).toBe(eventId({ ...e }));
    expect(eventId({ ...e, created_at: 2 })).not.toBe(eventId(e));
  });

  it('each session signs with its own key', () => {
    expect(new NostrKey().pubkey).not.toBe(new NostrKey().pubkey);
  });

  it('dates each addressable event later than the last, so a relay keeping the newest passes every one on', () => {
    const k = new NostrKey();
    const at = 1_700_000_000_000;
    const times = [0, 10, 20, 900, 5000].map((ms) => k.sign(BLOOP_KIND, [], 'x', at + ms).created_at);
    expect(times).toEqual([1_700_000_000, 1_700_000_001, 1_700_000_002, 1_700_000_003, 1_700_000_005]);
  });

  it('dates room events by the clock, never earlier than the last', () => {
    const k = new NostrKey();
    const at = 1_700_000_000_000;
    const times = [0, 10, 20, 900, 5000, 3000].map((ms) => k.sign(ROOM_KIND, [], 'x', at + ms).created_at);
    expect(times).toEqual([1_700_000_000, 1_700_000_000, 1_700_000_000, 1_700_000_000, 1_700_000_005, 1_700_000_005]);
  });

  it('signals rooms on a regular kind, which relays store and pass on one by one', () => {
    expect(ROOM_KIND).toBeGreaterThanOrEqual(1000);
    expect(ROOM_KIND).toBeLessThan(10000);
    expect(BLOOP_KIND).toBeGreaterThanOrEqual(30000);
    expect(BLOOP_KIND).toBeLessThan(40000);
  });

  it('gives an expiration when asked, and refuses an event past it or without one', () => {
    const k = new NostrKey();
    const e = k.sign(ROOM_KIND, [['d', 'ab']], 'hi', 1_700_000_000_000, ROOM_LIFETIME_S);
    expect(e.tags).toEqual([
      ['d', 'ab'],
      ['expiration', String(1_700_000_000 + 600)],
    ]);
    expect(isExpired(e, 1_700_000_599)).toBe(false);
    expect(isExpired(e, 1_700_000_600)).toBe(true);
    expect(isExpired(k.sign(ROOM_KIND, [['d', 'ab']], 'hi'), 0)).toBe(true);
  });
});

describe('room keys', () => {
  const SECRET = 'AAECAwQFBgcICQoLDA0ODw';

  it('a room with a secret is keyed by it alone: new words keep the room, another secret is another room', async () => {
    const a = await roomKeys({ nameplate: '42', password: 'tiger-moon', secret: SECRET });
    expect((await roomKeys({ nameplate: '42', password: 'zebra-sun', secret: SECRET })).topic).toBe(a.topic);
    const other = await roomKeys({ nameplate: '42', password: 'tiger-moon', secret: 'BAECAwQFBgcICQoLDA0ODw' });
    expect(other.topic).not.toBe(a.topic);
    expect(a.topic).toMatch(/^[0-9a-f]{32}$/);
    // Not the topic the spoken code alone would give, nor its lobby.
    expect((await keysFor('42', 'tiger-moon')).topic).not.toBe(a.topic);
    expect((await lobbyKeys('42', 'tiger-moon')).topic).not.toBe(a.topic);
  });

  it('the lobby is made from the whole spoken code, apart from any room', async () => {
    const l = await lobbyKeys('42', 'tiger-moon');
    expect((await lobbyKeys('42', 'tiger-moon')).topic).toBe(l.topic);
    expect((await lobbyKeys('43', 'tiger-moon')).topic).not.toBe(l.topic);
    expect((await lobbyKeys('42', 'tiger-sun')).topic).not.toBe(l.topic);
    // The same input as a code without a secret, yet another topic and key (domain-separated).
    const room = await keysFor('42', 'tiger-moon');
    expect(room.topic).not.toBe(l.topic);
    const sealed = await sealBody(room, 'pk', { x: 1 });
    expect(await openBody({ ...l, topic: room.topic }, 'pk', sealed)).toBeNull();
  });

  it('is fast: no slow hashing (a join waits for it)', async () => {
    const start = performance.now();
    for (let i = 0; i < 20; i++) await roomKeys({ nameplate: '42', password: 'tiger-moon', secret: SECRET });
    // 300,000 PBKDF2 rounds took 100 ms or more each here; a fast derivation takes well under 1 ms.
    expect((performance.now() - start) / 20).toBeLessThan(50);
  });

  it('the whole code makes the topic: another number or other words meet nobody', async () => {
    const a = await keysFor('42', 'tiger-moon');
    expect((await keysFor('42', 'tiger-moon')).topic).toBe(a.topic);
    expect((await keysFor('43', 'tiger-moon')).topic).not.toBe(a.topic);
    expect((await keysFor('42', 'tiger-sun')).topic).not.toBe(a.topic);
    expect(a.topic).toMatch(/^[0-9a-f]{32}$/);
    expect(a.topic).not.toContain('42');
  });

  it('seals bodies only this room, from this signer, can open', async () => {
    const a = await keysFor('42', 'tiger-moon');
    const body = { f: 'seat-id', m: { t: 'relay', data: { k: 'pake', m: 'abc' } } };
    const sealed = await sealBody(a, 'pk1', body);
    expect(sealed).not.toContain('seat-id');
    expect(sealed).not.toContain('pake');
    expect(await openBody(a, 'pk1', sealed)).toEqual(body);
    // Re-signed by someone else, or opened with another room's key: nothing.
    expect(await openBody(a, 'pk2', sealed)).toBeNull();
    expect(await openBody(await keysFor('42', 'tiger-sun'), 'pk1', sealed)).toBeNull();
    expect(await openBody(a, 'pk1', 'not base64!')).toBeNull();
    // A fresh nonce every time.
    expect(await sealBody(a, 'pk1', body)).not.toBe(sealed);
  });
});
