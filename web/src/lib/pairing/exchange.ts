import { ed25519 } from '@noble/curves/ed25519.js';
import { hkdf } from '@noble/hashes/hkdf.js';
import { sha256 } from '@noble/hashes/sha2.js';
import { concatBytes } from '@noble/hashes/utils.js';
import { base32Decode, base32Encode } from './base32.ts';
import { QR_PREFIX } from './code.ts';

/**
 * Pairing two devices once, ending in a shared 256-bit pair secret and each other's identity key.
 * A byte-for-byte port of `net/src/pairing.rs` (read its header for the design); fixtures in
 * `net/tests/fixtures/` check the two against each other.
 */

export type PairErrorCode = 'WrongCode' | 'BadMessage' | 'Reflected' | 'WrongDevice';

export class PairError extends Error {
  constructor(readonly code: PairErrorCode) {
    super(code);
  }
}

/** The device's Ed25519 identity: its 32-byte public key and a way to sign. */
export interface Signer {
  readonly publicKey: Uint8Array;
  sign(message: Uint8Array): Uint8Array;
}

/** The signer for a 32-byte Ed25519 seed (the device secret in `lib/identity.ts`). */
export const signerFromSeed = (seed: Uint8Array): Signer => ({
  publicKey: ed25519.getPublicKey(seed),
  sign: (message) => ed25519.sign(message, seed),
});

/** One side of a symmetric SPAKE2 exchange (the `pake/` WebAssembly). */
export interface Spake {
  message(): Uint8Array;
  finish(theirs: Uint8Array): Uint8Array;
}

export interface Paired {
  pairSecret: Uint8Array;
  /** The other device's identity key. */
  peer: Uint8Array;
}

const CONTEXT = 'bloop/pair/v1';
export { QR_PREFIX };
const SHOW = text('show');
const SCAN = text('scan');
const NONCE = 12;

function text(s: string) {
  return new TextEncoder().encode(s);
}

const expand = (key: Uint8Array, info: Uint8Array) => hkdf(sha256, key, undefined, info, 32);

/** Byte order, as Rust compares iroh public keys. */
export function compareBytes(a: Uint8Array, b: Uint8Array): number {
  for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) return a[i] - b[i];
  return a.length - b.length;
}

const sameBytes = (a: Uint8Array, b: Uint8Array) => compareBytes(a, b) === 0;

/** What a side signs: a value only the two session holders can compute, and its direction. */
const signedPart = (key: Uint8Array, label: Uint8Array) =>
  concatBytes(text(`${CONTEXT}/identity/`), expand(key, text(`${CONTEXT}/bind`)), label);

/** The one-use key that seals the identity sent by the side with this label. */
const sealKey = (key: Uint8Array, label: Uint8Array) =>
  crypto.subtle.importKey(
    'raw',
    expand(key, concatBytes(text(`${CONTEXT}/seal/`), label)),
    'AES-GCM',
    false,
    ['encrypt', 'decrypt'],
  );

/** Step 3 of either way: send `message`, then `finish` with theirs. */
export class Exchange {
  private constructor(
    private readonly key: Uint8Array,
    private readonly theirLabel: Uint8Array,
    private readonly own: Uint8Array,
    readonly message: Uint8Array,
    private readonly expected?: Uint8Array,
  ) {}

  static async create(
    key: Uint8Array,
    ownLabel: Uint8Array,
    theirLabel: Uint8Array,
    identity: Signer,
    expected?: Uint8Array,
  ): Promise<Exchange> {
    const plain = concatBytes(identity.publicKey, identity.sign(signedPart(key, ownLabel)));
    // A random nonce, because two devices may scan the same QR code (same key, same label).
    const nonce = crypto.getRandomValues(new Uint8Array(NONCE));
    const sealed = await crypto.subtle.encrypt(
      { name: 'AES-GCM', iv: nonce },
      await sealKey(key, ownLabel),
      plain,
    );
    const message = concatBytes(nonce, new Uint8Array(sealed));
    return new Exchange(key, theirLabel, identity.publicKey, message, expected);
  }

  /** Opens the other side's sealed identity, checks its signature, derives the pair secret. */
  async finish(theirs: Uint8Array): Promise<Paired> {
    if (theirs.length < NONCE) throw new PairError('WrongCode');
    let plain: Uint8Array;
    try {
      const opened = await crypto.subtle.decrypt(
        { name: 'AES-GCM', iv: theirs.slice(0, NONCE) },
        await sealKey(this.key, this.theirLabel),
        theirs.slice(NONCE),
      );
      plain = new Uint8Array(opened);
    } catch {
      throw new PairError('WrongCode');
    }
    if (plain.length !== 96) throw new PairError('BadMessage');
    const peer = plain.slice(0, 32);
    const signature = plain.subarray(32);
    if (!verifyStrict(signature, signedPart(this.key, this.theirLabel), peer))
      throw new PairError('BadMessage');
    if (sameBytes(peer, this.own)) throw new PairError('Reflected');
    if (this.expected && !sameBytes(this.expected, peer)) throw new PairError('WrongDevice');
    const [low, high] = compareBytes(this.own, peer) < 0 ? [this.own, peer] : [peer, this.own];
    const info = concatBytes(text(`${CONTEXT}/secret/`), low, high);
    return { pairSecret: expand(this.key, info), peer };
  }
}

function verifyStrict(signature: Uint8Array, message: Uint8Array, key: Uint8Array): boolean {
  try {
    return ed25519.verify(signature, message, key, { zip215: false });
  } catch {
    return false;
  }
}

/** Short-code pairing, step 1: send `message` on the code's topic. */
export class CodePairing {
  readonly message: Uint8Array;
  constructor(private readonly spake: Spake) {
    this.message = spake.message();
  }

  /** Step 2: with the other side's SPAKE2 message, returns the sealed identity to send. */
  async receive(theirs: Uint8Array, identity: Signer): Promise<Exchange> {
    if (sameBytes(theirs, this.message)) throw new PairError('Reflected');
    let key: Uint8Array;
    try {
      key = this.spake.finish(theirs);
    } catch {
      throw new PairError('BadMessage');
    }
    if (key.length !== 32) throw new PairError('BadMessage');
    return Exchange.create(key, this.message, theirs, identity);
  }
}

const qrTopic = (secret: Uint8Array) => expand(secret, text(`${CONTEXT}/qr-topic`));

/** QR pairing, the device that shows the code. */
export class ShowQr {
  /** The text to put in the QR code. It holds a secret: show it, never send it. */
  readonly payload: string;
  readonly topic: Uint8Array;
  constructor(
    publicKey: Uint8Array,
    private readonly secret = crypto.getRandomValues(new Uint8Array(32)),
  ) {
    this.payload = QR_PREFIX + base32Encode(concatBytes(publicKey, secret));
    this.topic = qrTopic(secret);
  }

  /** The exchange for whoever scans it. Its message can be sent right away. */
  exchange(identity: Signer) {
    return Exchange.create(this.secret, SHOW, SCAN, identity);
  }
}

/** QR pairing, the device that scans the code. */
export class ScannedQr {
  readonly topic: Uint8Array;
  private constructor(
    readonly shower: Uint8Array,
    private readonly secret: Uint8Array,
  ) {
    this.topic = qrTopic(secret);
  }

  static parse(payload: string): ScannedQr {
    const body = payload.trim();
    const bytes = body.startsWith(QR_PREFIX) ? base32Decode(body.slice(QR_PREFIX.length)) : undefined;
    if (bytes?.length !== 64) throw new PairError('BadMessage');
    const shower = bytes.slice(0, 32);
    try {
      ed25519.Point.fromBytes(shower);
    } catch {
      throw new PairError('BadMessage');
    }
    return new ScannedQr(shower, bytes.slice(32));
  }

  /** The exchange with the shower; it fails unless the answer is signed by the key in the code. */
  exchange(identity: Signer) {
    return Exchange.create(this.secret, SCAN, SHOW, identity, this.shower);
  }
}
