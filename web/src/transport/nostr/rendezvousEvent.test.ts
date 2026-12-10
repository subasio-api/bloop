import { describe, expect, it } from 'vitest';
import { incomingSlot, openRecord, outgoingSlot } from '../../lib/rendezvous.ts';
import { LIFETIME_S, RENDEZVOUS_KIND, sealedIn, slotEvent } from './rendezvousEvent.ts';
import { isValidEvent } from './event.ts';

const hex = (n: number) => n.toString(16).padStart(2, '0').repeat(32);
const SECRET = new Uint8Array(32).fill(9);
const NOW = 1_796_700_000;
const out = outgoingSlot(SECRET, hex(1), hex(2), 20_795);

describe('presence as a Nostr event', () => {
  it('is a signed addressable event under the slot key, with a short life', async () => {
    const ev = await slotEvent(out, NOW, NOW);
    expect(isValidEvent(ev)).toBe(true);
    expect(ev.kind).toBe(RENDEZVOUS_KIND);
    expect(ev.pubkey).toBe(out.author);
    expect(ev.tags).toEqual([
      ['d', ''],
      ['expiration', String(NOW + LIFETIME_S)],
    ]);
  });

  it('carries a record only the reader can open, and says nothing else', async () => {
    const ev = await slotEvent(out, NOW, NOW);
    const got = sealedIn(ev, NOW + 1)!;
    expect(got.author).toBe(out.author);
    const reader = incomingSlot(SECRET, hex(2), hex(1), 20_795);
    expect(await openRecord(reader, got.sealed)).toEqual({ published: NOW });
    expect(JSON.stringify(ev)).not.toMatch(/bloop|presence/i);
  });

  it('is refused when expired, altered, or of another kind', async () => {
    const ev = await slotEvent(out, NOW, NOW);
    expect(sealedIn(ev, NOW + LIFETIME_S)).toBeUndefined();
    expect(sealedIn({ ...ev, content: ev.content.slice(1) + 'A' }, NOW)).toBeUndefined();
    expect(sealedIn({ ...ev, kind: 1 }, NOW)).toBeUndefined();
    expect(sealedIn({ ...ev, tags: [['d', '']] }, NOW)).toBeUndefined();
    expect(sealedIn('nope', NOW)).toBeUndefined();
  });
});
