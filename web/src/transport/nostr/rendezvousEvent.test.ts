import { describe, expect, it } from 'vitest';
import { SEALED_LEN, incomingSlot, openRecord, outgoingSlot } from '../../lib/rendezvous.ts';
import { LIFETIME_S, RENDEZVOUS_KIND, presenceD, sealedIn, slotEvent } from './rendezvousEvent.ts';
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
      ['d', presenceD(out.author)],
      ['expiration', String(NOW + LIFETIME_S)],
    ]);
    // Bloop's own addressable kind, not NIP-78's read-restricted application-data kind.
    expect(ev.kind).toBe(37571);
  });

  it('carries a record sealed by the app as it is, and never one of the wrong size', async () => {
    const fromApp = new Uint8Array(SEALED_LEN).fill(5);
    const ev = await slotEvent(out, NOW, NOW, { sealed: fromApp });
    expect(isValidEvent(ev)).toBe(true);
    expect(sealedIn(ev, NOW)?.sealed).toEqual(fromApp);
    const short = await slotEvent(out, NOW, NOW, { sealed: new Uint8Array(10), knock: NOW - 3 });
    const plain = sealedIn(short, NOW)?.sealed;
    expect(plain?.length).toBe(SEALED_LEN);
    const read = incomingSlot(SECRET, hex(2), hex(1), 20_795);
    expect(await openRecord(read, plain!)).toEqual({ published: NOW, knock: NOW - 3 });
  });

  it('has a d made with BLAKE3 from the author, as the app makes it', () => {
    // The same vector is in `net/src/nostr.rs` (`the_d_tag_matches_the_browser`).
    expect(presenceD('11'.repeat(32))).toBe('b7dd99c15f29681c8537f1a445e738c4');
    expect(presenceD(out.author)).not.toBe(presenceD(hex(3)));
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
    expect(sealedIn({ ...ev, tags: [['d', presenceD(out.author)]] }, NOW)).toBeUndefined();
    expect(sealedIn('nope', NOW)).toBeUndefined();
  });
});
