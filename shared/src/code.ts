import { WORDS } from './words.ts';

export interface RoomCode {
  /** Public: the server sees only this. */
  nameplate: string;
  /** Secret: the PAKE password, never sent to any server. */
  password: string;
}

const pick = (n: number) => crypto.getRandomValues(new Uint32Array(1))[0] % n;

export function newCode(): RoomCode {
  return { nameplate: String(1 + pick(99)), password: `${WORDS[pick(256)]}-${WORDS[pick(256)]}` };
}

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

/** Link keeps the secret in the fragment, which browsers never send to a server. */
export function roomLink(origin: string, code: RoomCode): string {
  return `${origin}/r/${code.nameplate}#${code.password}`;
}

export function codeFromLocation(pathname: string, hash: string): RoomCode | null {
  const m = pathname.match(/^\/r\/(\d{1,4})\/?$/);
  if (!m) return null;
  const [a, b] = decodeURIComponent(hash.slice(1)).split('-');
  return parseCode(`${a}-${m[1]}-${b}`);
}
