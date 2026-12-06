import { describe, expect, it } from 'vitest';
import { RelayChannel, openFrame, sealFrame, unwrap, wrap } from './relayChannel.ts';

const newKey = () =>
  crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);

describe('relay frames', () => {
  it('round-trips and carries no plaintext', async () => {
    const key = await newKey();
    const plain = new TextEncoder().encode('secret secret secret');
    const frame = await sealFrame(key, 1, plain);
    expect(Buffer.from(frame).includes(Buffer.from('secret'))).toBe(false);
    const opened = await openFrame(key, frame);
    expect(opened.ch).toBe(1);
    expect(new TextDecoder().decode(opened.bytes)).toBe('secret secret secret');
  });

  it('refuses tampered ciphertext, another key, and a frame moved to the other channel', async () => {
    const key = await newKey();
    const frame = await sealFrame(key, 0, new Uint8Array([1, 2, 3]));
    const bad = frame.slice();
    bad[bad.length - 1] ^= 1;
    await expect(openFrame(key, bad)).rejects.toThrow();
    await expect(openFrame(await newKey(), frame)).rejects.toThrow();
    const moved = frame.slice();
    moved[0] = 1;
    await expect(openFrame(key, moved)).rejects.toThrow();
  });

  it('never repeats a nonce', async () => {
    const key = await newKey();
    const ivs = new Set<string>();
    for (let i = 0; i < 500; i++) ivs.add(Buffer.from((await sealFrame(key, 1, new Uint8Array(1))).subarray(1, 13)).toString('hex'));
    expect(ivs.size).toBe(500);
  });

  it('wraps and unwraps the server envelope', async () => {
    const key = await newKey();
    const frame = await sealFrame(key, 0, new Uint8Array(4));
    const u = unwrap(wrap('abc-123', frame))!;
    expect(u.peerId).toBe('abc-123');
    expect([...u.frame]).toEqual([...frame]);
    expect(unwrap(new Uint8Array([200, 1, 2]))).toBeNull();
  });
});

describe('RelayChannel', () => {
  it('delivers in order, reports drained, and closes', async () => {
    const key = await newKey();
    const wire: Uint8Array[] = [];
    const a = new RelayChannel(1, (f) => wire.push(f), () => key);
    a.bufferedAmountLowThreshold = 0;
    let low = 0;
    a.addEventListener('bufferedamountlow', () => low++);
    for (let i = 0; i < 5; i++) a.send(new Uint8Array([i]));
    await new Promise((r) => setTimeout(r, 50));
    expect(a.bufferedAmount).toBe(0);
    expect(low).toBeGreaterThan(0);
    const b = new RelayChannel(1, () => {}, () => key);
    const got: number[] = [];
    b.onmessage = (e) => got.push(new Uint8Array(e.data as ArrayBuffer)[0]);
    for (const f of wire) b.receive((await openFrame(key, f)).bytes);
    expect(got).toEqual([0, 1, 2, 3, 4]);
    let closed = false;
    a.onclose = () => (closed = true);
    a.close();
    expect(closed).toBe(true);
    a.send(new Uint8Array(1));
    expect(a.bufferedAmount).toBe(0);
  });
});
