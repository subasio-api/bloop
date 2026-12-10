import { signalTls } from './csp.ts';

/** Signaling server host. In dev it's this page's own host (Vite proxies it); in production set VITE_SIGNAL_HOST. */
const configured: string | undefined = import.meta.env.VITE_SIGNAL_HOST || undefined;
export const SIGNAL_HOST: string = configured ?? location.host;
const tls = signalTls(configured, location.protocol);
export const SIGNAL_HTTP = `${tls ? 'https' : 'http'}://${SIGNAL_HOST}`;
export const SIGNAL_WS_PROTOCOL = tls ? 'wss' : 'ws';

/**
 * Public Nostr relays to signal through instead of the Worker (VITE_NOSTR_RELAYS, wss:// URLs separated
 * by commas); none by default until item 66 runs both. Dev builds also read `bloop-test-nostr`, so a
 * test can point the page at a local relay.
 */
export function nostrRelays(): string[] {
  const test = import.meta.env.DEV ? localStorage.getItem('bloop-test-nostr') : null;
  const list: string = test ?? import.meta.env.VITE_NOSTR_RELAYS ?? '';
  return list
    .split(',')
    .map((u) => u.trim())
    .filter((u) => /^wss?:\/\/[^\s/]+/.test(u));
}
