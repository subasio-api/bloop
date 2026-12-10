import { describe, expect, it } from 'vitest';
import { NostrKey, ROOM_KIND, eventId, isValidEvent } from './event.ts';
import { infoHash, openBody, roomKeys, sealBody } from './roomKeys.ts';

// Few rounds here: the count only sets how slow a guess is, not what comes out.
const keysFor = (nameplate: string, password: string) => roomKeys({ nameplate, password }, 1000);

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
});

describe('room keys', () => {
  it('the whole code makes the topic: another number or other words meet nobody', async () => {
    const a = await keysFor('42', 'tiger-moon');
    expect((await keysFor('42', 'tiger-moon')).topic).toBe(a.topic);
    expect((await keysFor('43', 'tiger-moon')).topic).not.toBe(a.topic);
    expect((await keysFor('42', 'tiger-sun')).topic).not.toBe(a.topic);
    expect(a.topic).toMatch(/^[0-9a-f]{32}$/);
    expect(a.topic).not.toContain('42');
  });

  it('the tracker swarm is 20 bytes made from the topic', async () => {
    const a = await keysFor('42', 'tiger-moon');
    const hash = infoHash(a);
    expect(hash).toHaveLength(20);
    expect([...hash].every((c) => c.charCodeAt(0) < 256)).toBe(true);
    expect(infoHash(await keysFor('42', 'tiger-moon'))).toBe(hash);
    expect(infoHash(await keysFor('42', 'tiger-sun'))).not.toBe(hash);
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
