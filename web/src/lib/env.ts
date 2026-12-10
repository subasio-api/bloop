import { signalTls } from './csp.ts';
import {
  PUBLIC_IROH_RELAYS,
  PUBLIC_NOSTR_RELAYS,
  PUBLIC_TRACKERS,
  signalList,
  wsUrls,
} from './publicSignal.ts';

/** Signaling server host. In dev it's this page's own host (Vite proxies it); in production set VITE_SIGNAL_HOST. */
const configured: string | undefined = import.meta.env.VITE_SIGNAL_HOST || undefined;
export const SIGNAL_HOST: string = configured ?? location.host;
const tls = signalTls(configured, location.protocol);
export const SIGNAL_HTTP = `${tls ? 'https' : 'http'}://${SIGNAL_HOST}`;
export const SIGNAL_WS_PROTOCOL = tls ? 'wss' : 'ws';

/**
 * Public Nostr relays to signal through beside the Worker. Production builds use the public list in
 * `publicSignal.ts` (or VITE_NOSTR_RELAYS); dev builds only VITE_NOSTR_RELAYS or `bloop-test-nostr`,
 * so a test can point the page at a local relay and dev never reaches public ones.
 */
export const nostrRelays = (): string[] =>
  wsList('bloop-test-nostr', import.meta.env.VITE_NOSTR_RELAYS, PUBLIC_NOSTR_RELAYS);

/** Public WebSocket (WebTorrent) trackers, the same way (VITE_TRACKERS; dev: `bloop-test-trackers`). */
export const trackers = (): string[] =>
  wsList('bloop-test-trackers', import.meta.env.VITE_TRACKERS, PUBLIC_TRACKERS);

/** iroh relays for sessions the Worker can't relay, the same way (VITE_IROH_RELAYS; dev: `bloop-test-iroh-relays`). */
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
