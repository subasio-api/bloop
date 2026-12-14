import { codeFromLocation, type RoomCode } from '@bloop/shared';
import { pageLocation, pageUrl } from '../platform/page.ts';

export type Route =
  | { page: 'home' }
  | { page: 'join'; hint?: string }
  | { page: 'room'; code: RoomCode; create: boolean }
  /** Add a person: pair once by code or QR code, then they are saved on this device. A code pasted
   *  elsewhere (`start`) lives only in history state, never in the URL. */
  | { page: 'pair'; start?: PairStart }
  /** My people: everyone saved on this device. */
  | { page: 'people' }
  /** Nearby (desktop app): a Wi-Fi link this device makes or joins, for two devices with no shared network. */
  | { page: 'nearby' }
  /** Boost speed: a phone gets a page on this computer's own Wi-Fi (the page there needs the app). */
  | { page: 'boost' }
  /** A 1-on-1 with a saved person. Their key lives only in history state, never in the URL. */
  | { page: 'with'; key?: string }
  /** Offline pairing. The code lives only in history state: it never goes into a URL. */
  | { page: 'offline'; code?: RoomCode; role?: 'host' | 'guest' };

export function readRoute(): Route {
  const { pathname, hash } = pageLocation();
  if (pathname === '/offline') {
    const s = history.state?.offline as
      { role: 'host' | 'guest'; nameplate: string; password: string } | undefined;
    return s
      ? { page: 'offline', role: s.role, code: { nameplate: s.nameplate, password: s.password } }
      : { page: 'offline' };
  }
  if (pathname.startsWith('/r/')) {
    const code = codeFromLocation(pathname, hash);
    if (code) return { page: 'room', code, create: Boolean(history.state?.create) };
    return {
      page: 'join',
      hint: 'That link is missing part of the code. Type the whole code instead.',
    };
  }
  if (pathname === '/join') return { page: 'join' };
  if (pathname === '/pair') {
    const start = readPairStart(history.state?.pair);
    return start ? { page: 'pair', start } : { page: 'pair' };
  }
  if (pathname === '/people') return { page: 'people' };
  if (pathname === '/nearby') return { page: 'nearby' };
  if (pathname === '/boost') return { page: 'boost' };
  if (pathname === '/with') {
    const key: unknown = history.state?.with;
    return { page: 'with', ...(typeof key === 'string' ? { key } : {}) };
  }
  return { page: 'home' };
}

export function go(path: string, state: unknown = null, replace = false) {
  if (replace) history.replaceState(state, '', pageUrl(path));
  else history.pushState(state, '', pageUrl(path));
  dispatchEvent(new PopStateEvent('popstate'));
}

/** Shows `path` in the address bar without leaving the page (the room learned its secret or new words). */
export const showPath = (path: string) => history.replaceState(history.state, '', pageUrl(path));

/** A pairing code or QR text typed somewhere else, to start "Add a person" with. */
export type PairStart =
  | { kind: 'enter-code'; code: { nameplate: number; words: readonly [string, string] } }
  | { kind: 'scan-qr'; payload: string };

/** Opens "Add a person", already pairing with `start` if given. */
export const openPair = (start?: PairStart) => go('/pair', start ? { pair: start } : null);

function readPairStart(s: unknown): PairStart | undefined {
  if (!s || typeof s !== 'object') return undefined;
  const v = s as Record<string, unknown>;
  if (v.kind === 'scan-qr' && typeof v.payload === 'string') return { kind: 'scan-qr', payload: v.payload };
  if (v.kind !== 'enter-code' || !v.code || typeof v.code !== 'object') return undefined;
  const c = v.code as { nameplate?: unknown; words?: unknown };
  const w = c.words;
  if (typeof c.nameplate !== 'number' || !Array.isArray(w) || w.length !== 2) return undefined;
  if (typeof w[0] !== 'string' || typeof w[1] !== 'string') return undefined;
  return { kind: 'enter-code', code: { nameplate: c.nameplate, words: [w[0], w[1]] } };
}

/** Opens the 1-on-1 with a saved person. */
export const openOneOnOne = (key: string) => go('/with', { with: key });

export { roomPath } from '@bloop/shared';
