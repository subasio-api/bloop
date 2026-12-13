import { PUBLIC_IROH_RELAYS, PUBLIC_NOSTR_RELAYS, signalList, wsUrls } from './publicSignal.ts';

/**
 * Public Nostr relays to signal through. Production builds use the public list in `publicSignal.ts`
 * (or VITE_NOSTR_RELAYS); dev builds only VITE_NOSTR_RELAYS or `bloop-test-nostr`, so a test can point
 * the page at a local relay and dev never reaches public ones.
 */
export const nostrRelays = (): string[] =>
  wsList('bloop-test-nostr', import.meta.env.VITE_NOSTR_RELAYS, PUBLIC_NOSTR_RELAYS);

/** iroh relays for the encrypted relay route, the same way (VITE_IROH_RELAYS; dev: `bloop-test-iroh-relays`). */
export const irohRelays = (): string[] =>
  wsList('bloop-test-iroh-relays', import.meta.env.VITE_IROH_RELAYS, PUBLIC_IROH_RELAYS);

function wsList(testKey: string, configured: string | undefined, defaults: string[]): string[] {
  if (!import.meta.env.DEV) return signalList(configured, defaults);
  return wsUrls(onThisHost(localStorage.getItem(testKey) ?? configured ?? ''));
}

/**
 * Dev only: a path like `/nostr` means this page's own host, which Vite proxies to the local relay
 * (`scripts/dev.mjs`), so a phone on `dev:phone` reaches it over the same HTTPS address.
 */
function onThisHost(list: string): string {
  const scheme = location.protocol === 'https:' ? 'wss' : 'ws';
  return list
    .split(',')
    .map((u) => (u.trim().startsWith('/') ? `${scheme}://${location.host}${u.trim()}` : u))
    .join(',');
}

/** Where the public web app lives. Links and QR codes made by the desktop app or a copy opened from disk point here. */
export const DEFAULT_WEB_ORIGIN = 'https://bloop-ed3.pages.dev';

/** VITE_PUBLIC_WEB_ORIGIN if it is an http(s) URL (only its origin is kept), else the default. */
export function publicWebOrigin(
  configured: string | undefined = import.meta.env.VITE_PUBLIC_WEB_ORIGIN,
): string {
  try {
    const url = new URL((configured ?? '').trim());
    if (url.protocol === 'https:' || url.protocol === 'http:') return url.origin;
  } catch {
    // Not a URL: the default below.
  }
  return DEFAULT_WEB_ORIGIN;
}
