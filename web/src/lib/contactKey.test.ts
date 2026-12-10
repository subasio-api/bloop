import { describe, expect, it } from 'vitest';
import { ed25519, x25519 } from '@noble/curves/ed25519.js';
import { bytesToHex } from '@noble/hashes/utils.js';
import { contactSecret } from './contactKey.ts';

const device = () => {
  const secret = ed25519.utils.randomSecretKey();
  return { secret, key: bytesToHex(ed25519.getPublicKey(secret)) };
};

describe('contact secret (a room contact’s rendezvous key)', () => {
  const a = device();
  const b = device();
  const c = device();

  it('is the same on both sides', () => {
    const ab = contactSecret(a.secret, b.key);
    expect(ab).toHaveLength(32);
    expect(bytesToHex(ab)).toBe(bytesToHex(contactSecret(b.secret, a.key)));
  });

  it('is different for every pair, so two contacts’ records can’t be linked', () => {
    const all = [contactSecret(a.secret, b.key), contactSecret(a.secret, c.key), contactSecret(c.secret, b.key)];
    expect(new Set(all.map(bytesToHex)).size).toBe(3);
  });

  it('is not the raw key agreement output (it is bound to both keys and a label)', () => {
    const raw = x25519.getSharedSecret(
      ed25519.utils.toMontgomerySecret(a.secret),
      ed25519.utils.toMontgomery(ed25519.getPublicKey(b.secret)),
    );
    expect(bytesToHex(contactSecret(a.secret, b.key))).not.toBe(bytesToHex(raw));
  });

  it('only the two devices can work it out: a third key gives something else', () => {
    // C knows both public keys but not A's or B's secret.
    expect(bytesToHex(contactSecret(c.secret, a.key))).not.toBe(bytesToHex(contactSecret(a.secret, b.key)));
  });

  it('refuses your own key, a malformed key and a low-order point', () => {
    expect(() => contactSecret(a.secret, a.key)).toThrow();
    expect(() => contactSecret(a.secret, 'zz')).toThrow();
    expect(() => contactSecret(a.secret, b.key.slice(2))).toThrow();
    // The Edwards identity point: every shared secret with it would be all zeros.
    expect(() => contactSecret(a.secret, '01' + '00'.repeat(31))).toThrow();
  });
});
