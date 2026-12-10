import { codeFromLocation, type RoomCode } from '@bloop/shared';
import { pageLocation, pageUrl } from '../platform/page.ts';

export type Route =
  | { page: 'home' }
  | { page: 'join'; hint?: string }
  | { page: 'room'; code: RoomCode; create: boolean }
  /** Add a person: pair once by code or QR code, then they are saved on this device. */
  | { page: 'pair' }
  /** My people: everyone saved on this device. */
  | { page: 'people' }
  /** Nearby (desktop app): a Wi-Fi link this device makes or joins, for two devices with no shared network. */
  | { page: 'nearby' }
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
  if (pathname === '/pair') return { page: 'pair' };
  if (pathname === '/people') return { page: 'people' };
  if (pathname === '/nearby') return { page: 'nearby' };
  return { page: 'home' };
}

export function go(path: string, state: unknown = null, replace = false) {
  if (replace) history.replaceState(state, '', pageUrl(path));
  else history.pushState(state, '', pageUrl(path));
  dispatchEvent(new PopStateEvent('popstate'));
}

export const roomPath = (c: RoomCode) => `/r/${c.nameplate}#${c.password}`;
