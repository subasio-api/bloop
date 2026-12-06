import { describe, expect, it } from 'vitest';
import { EMOJI } from './emoji.ts';
import { fingerprint, open, safetyEmojis, seal, sessionHash, signalKey } from './crypto.ts';

describe('crypto', () => {
  it('has 256 distinct emojis', () => {
    expect(EMOJI).toHaveLength(256);
    expect(new Set(EMOJI).size).toBe(256);
  });
  it('opens only with the same PAKE key', async () => {
    const k1 = await signalKey(new Uint8Array(32).fill(1));
    const k2 = await signalKey(new Uint8Array(32).fill(2));
    const box = await seal(k1, { sdp: 'x' });
    expect(await open(k1, box)).toEqual({ sdp: 'x' });
    await expect(open(k2, box)).rejects.toThrow();
  });
  it('gives both sides the same emojis regardless of order', () => {
    const k = new Uint8Array(32).fill(7);
    const a = safetyEmojis(sessionHash(k, 'sha-256 aa', 'sha-256 bb'));
    expect(safetyEmojis(sessionHash(k, 'sha-256 bb', 'sha-256 aa'))).toEqual(a);
    expect(safetyEmojis(sessionHash(k, 'sha-256 aa', 'sha-256 cc'))).not.toEqual(a);
  });
  it('reads the DTLS fingerprint from SDP', () => {
    expect(fingerprint('v=0\r\na=fingerprint:sha-256 AB:CD\r\n')).toBe('sha-256 ab:cd');
  });
});
