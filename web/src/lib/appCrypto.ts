/**
 * App-layer encryption on top of WebRTC's own DTLS (and on top of the relay's frame encryption).
 * Keys come from HKDF over the PAKE key plus both identity keys; every transfer gets its own fresh key.
 * Nonces are counters, never random: one Sealer never repeats a nonce, and an Opener refuses replays.
 */
import { blake3 } from '@noble/hashes/blake3.js';
import { tokenFor, type FruitToken } from './fruit.ts';

const enc = new TextEncoder();

/** Which stream a frame belongs to. Part of every nonce and of the authenticated data. */
export const Stream = { hi: 0, ctrl: 1, data: 2 } as const;
export type StreamId = (typeof Stream)[keyof typeof Stream];

/** Bytes a data frame adds to its plaintext: 4 transfer tag + 8 counter + 16 GCM tag. */
export const DATA_OVERHEAD = 4 + 8 + 16;

const sortedIds = (a: string, b: string) => [a, b].sort().join('|');

/** HKDF base from the PAKE key; every app key is derived from it with its own salt and label. */
export const appBase = (pakeKey: Uint8Array) =>
  crypto.subtle.importKey('raw', pakeKey as BufferSource, 'HKDF', false, ['deriveKey']);

function derive(base: CryptoKey, salt: string, info: string): Promise<CryptoKey> {
  return crypto.subtle.deriveKey(
    { name: 'HKDF', hash: 'SHA-256', salt: enc.encode(salt), info: enc.encode(info) },
    base,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
}

/** The key for control messages between two devices: PAKE key + both identity keys (order-independent). */
export const deriveAppKey = (base: CryptoKey, idA: string, idB: string) =>
  derive(base, sortedIds(idA, idB), 'bloop/v1/app');

/** A fresh key for one transfer attempt: the sender picks `salt` (random, 16 bytes) and sends it in the offer. */
export const deriveTransferKey = (base: CryptoKey, idA: string, idB: string, salt: Uint8Array) =>
  derive(base, sortedIds(idA, idB) + '|' + Array.from(salt, (b) => b.toString(16).padStart(2, '0')).join(''), 'bloop/v1/xfer');

/** 12-byte nonce: [direction][stream][0][0][64-bit counter]. */
export function nonce(dir: 0 | 1, stream: StreamId, counter: number): Uint8Array {
  const n = new Uint8Array(12);
  n[0] = dir;
  n[1] = stream;
  new DataView(n.buffer).setBigUint64(4, BigInt(counter));
  return n;
}

const aad = (dir: 0 | 1, stream: StreamId) => Uint8Array.of(dir, stream);

/** Encrypts one direction of one stream. Output frame: [counter 8][ciphertext + tag]. */
export class Sealer {
  private counter = 0;
  constructor(
    private key: CryptoKey,
    private dir: 0 | 1,
    private stream: StreamId,
  ) {}

  async seal(bytes: Uint8Array): Promise<Uint8Array> {
    const c = this.counter++;
    const ct = new Uint8Array(
      await crypto.subtle.encrypt(
        { name: 'AES-GCM', iv: nonce(this.dir, this.stream, c) as BufferSource, additionalData: aad(this.dir, this.stream) as BufferSource },
        this.key,
        bytes as BufferSource,
      ),
    );
    const out = new Uint8Array(8 + ct.length);
    new DataView(out.buffer).setBigUint64(0, BigInt(c));
    out.set(ct, 8);
    return out;
  }
}

/** Thrown for a frame whose counter was seen already (said again after a route change). */
export const REPLAYED = 'replayed frame';

/**
 * Decrypts the other side's direction of one stream. Counters must strictly increase: replays and
 * reordering fail. `consecutive` (file chunks, written one after another): a skipped counter fails
 * too, since a chunk went missing.
 */
export class Opener {
  private last = -1;
  constructor(
    private key: CryptoKey,
    /** The direction of the SENDER. */
    private dir: 0 | 1,
    private stream: StreamId,
    private consecutive = false,
  ) {}

  async open(frame: Uint8Array): Promise<Uint8Array> {
    if (frame.length < 8 + 16) throw new Error('short frame');
    const c = Number(new DataView(frame.buffer, frame.byteOffset, 8).getBigUint64(0));
    if (c <= this.last) throw new Error(REPLAYED);
    const pt = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: nonce(this.dir, this.stream, c) as BufferSource, additionalData: aad(this.dir, this.stream) as BufferSource },
      this.key,
      frame.subarray(8) as BufferSource,
    );
    // Only an authentic frame says one went missing, or moves the counter forward.
    if (this.consecutive && c !== this.last + 1) throw new Error('missing frame');
    this.last = c;
    return new Uint8Array(pt);
  }
}

/** Both devices' identity keys give the same safety hash, in any order. Stable across sessions. */
export function safetyHash(keyA: string, keyB: string): Uint8Array {
  return blake3(enc.encode('bloop/v1/safety|' + sortedIds(keyA, keyB)));
}

/** Four labelled fruits from the safety hash. */
export const safetyFruits = (h: Uint8Array): FruitToken[] => Array.from(h.slice(0, 4), tokenFor);

/** Six digits to read aloud, from different bytes than the fruits. */
export function safetyNumber(h: Uint8Array): string {
  const n = new DataView(h.buffer, h.byteOffset + 4, 4).getUint32(0);
  return String(n % 1_000_000).padStart(6, '0');
}
