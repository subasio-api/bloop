import { sha256 } from '@noble/hashes/sha2.js';
import { WORDS } from '@bloop/shared';

/**
 * The short pairing code, such as `7-acorn-amber` (port of `net/src/pair_code.rs`): a public number
 * that picks the relay topic, and two secret words that are the SPAKE2 password and never leave the
 * device.
 */
export interface PairCode {
  readonly nameplate: number;
  readonly words: readonly [string, string];
}

/** How the text of a pairing QR code starts (the rest is base32). */
export const QR_PREFIX = 'BLOOP1';

/** The highest number a code uses. */
export const MAX_NAMEPLATE = 999;

const pick = (n: number) => crypto.getRandomValues(new Uint32Array(1))[0] % n;

/** A new random code: 1 to 999 and two of the 256 words (16 secret bits, guessable only live). */
export function generateCode(): PairCode {
  return { nameplate: 1 + pick(MAX_NAMEPLATE), words: [WORDS[pick(256)], WORDS[pick(256)]] };
}

/** Reads a code as people type it: `7-acorn-amber`, `7 Acorn Amber`, `007 acorn,amber`. */
export function parseCode(input: string): PairCode | undefined {
  const parts = input
    .toLowerCase()
    .split(/[^a-z0-9]/)
    .filter(Boolean);
  if (parts.length !== 3) return undefined;
  const [number, first, second] = parts;
  if (number.length > 4 || !/^[0-9]+$/.test(number)) return undefined;
  const nameplate = Number(number);
  if (nameplate < 1 || nameplate > MAX_NAMEPLATE) return undefined;
  if (!WORDS.includes(first) || !WORDS.includes(second)) return undefined;
  return { nameplate, words: [first, second] };
}

export const formatCode = (c: PairCode) => `${c.nameplate}-${c.words[0]}-${c.words[1]}`;

/** The SPAKE2 password. */
export const codePassword = (c: PairCode) => `${c.words[0]}-${c.words[1]}`;

/** The SPAKE2 context: binds the exchange to this code's number. */
export const codeContext = (c: PairCode) => `bloop/pair/v1/code/${c.nameplate}`;

/** The relay topic. It comes from the number alone, so the relay learns nothing of the words. */
export function codeTopic(c: PairCode): Uint8Array {
  const label = new TextEncoder().encode('bloop/pair/v1/code-topic/');
  const input = new Uint8Array(label.length + 2);
  input.set(label);
  new DataView(input.buffer).setUint16(label.length, c.nameplate);
  return sha256(input);
}
