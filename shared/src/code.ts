import { WORDS } from './words.ts';

export interface RoomCode {
  /** Public: the Worker sees only this. */
  nameplate: string;
  /** The two spoken words (or a 1-on-1's or self-test's long password). Never sent to any server. */
  password: string;
  /**
   * The room's 128-bit secret (base64url, 22 characters), made by its host and carried by links and
   * QR codes, never spoken. With it a room's signaling topic and key, and every device's PAKE, are as
   * strong as a key. Someone who only has the spoken code fetches it from the host first.
   */
  secret?: string;
}

const pick = (n: number) => crypto.getRandomValues(new Uint32Array(1))[0] % n;

const SECRET = /^[A-Za-z0-9_-]{22}$/;

/** Two random words from the list, as a spoken code's password. */
export const newWords = () => `${WORDS[pick(256)]}-${WORDS[pick(256)]}`;

/**
 * A new room's code. The number is 1–99, so it is short to say; `grow` widens it when the short ones
 * are crowded (a server said "taken"): once to 100–999, then to 1000–9999.
 */
export function newCode(grow = 0): RoomCode {
  const [low, span] = grow <= 0 ? [1, 99] : grow === 1 ? [100, 900] : [1000, 9000];
  const secret = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(16))))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
  return { nameplate: String(low + pick(span)), password: newWords(), secret };
}

/** Two words from the list: a spoken code's password (a 1-on-1's or the self-test's is long and random). */
export function isSpoken(password: string): boolean {
  const [a, b, ...rest] = password.split('-');
  return !rest.length && WORDS.includes(a) && WORDS.includes(b);
}

/** The spoken code: word-number-word. The secret is never part of it. */
export function formatCode({ nameplate, password }: RoomCode): string {
  const [a, b] = password.split('-');
  return `${a}-${nameplate}-${b}`;
}

/** Accepts "tiger-42-moon", spaces, capitals and stray punctuation. Returns null if it can't be a code. */
export function parseCode(input: string): RoomCode | null {
  const parts = input
    .toLowerCase()
    .trim()
    .split(/[^a-z0-9]+/)
    .filter(Boolean);
  if (parts.length !== 3) return null;
  const [a, n, b] = parts;
  if (!/^\d{1,4}$/.test(n) || !WORDS.includes(a) || !WORDS.includes(b)) return null;
  return { nameplate: String(Number(n)), password: `${a}-${b}` };
}

/** The link's path and fragment: `/r/42#tiger-moon.<secret>`. */
export const roomPath = (c: RoomCode) =>
  `/r/${c.nameplate}#${c.password}${c.secret ? `.${c.secret}` : ''}`;

/** Link keeps the words and the secret in the fragment, which browsers never send to a server. */
export function roomLink(origin: string, code: RoomCode): string {
  return `${origin}${roomPath(code)}`;
}

/** A room link's code. A link made before rooms had secrets (no `.secret`) still reads, without one. */
export function codeFromLocation(pathname: string, hash: string): RoomCode | null {
  const m = pathname.match(/^\/r\/(\d{1,4})\/?$/);
  if (!m) return null;
  const [words, secret, ...rest] = decodeURIComponent(hash.slice(1)).split('.');
  if (rest.length || (secret !== undefined && !SECRET.test(secret))) return null;
  const [a, b] = words.split('-');
  const code = parseCode(`${a}-${m[1]}-${b}`);
  return code && secret ? { ...code, secret } : code;
}
