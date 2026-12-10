// The public Nostr relays and WebSocket trackers a production build signals through beside the
// Worker (item 66), and the iroh relays it relays through. The CSP names exactly these hosts (`csp.ts`),
// so a build can reach no others. VITE_NOSTR_RELAYS, VITE_TRACKERS and VITE_IROH_RELAYS replace a list
// (wss:// URLs separated by commas); "none" empties it.

export const PUBLIC_NOSTR_RELAYS = ['wss://relay.damus.io', 'wss://nos.lol', 'wss://relay.primal.net'];
export const PUBLIC_TRACKERS = ['wss://tracker.openwebtorrent.com', 'wss://tracker.webtorrent.dev'];
/**
 * n0's public iroh relays (iroh 1.6 `defaults.rs`), for sessions the Worker can't relay (item 70):
 * free, no account, rate-limited. The first is where this device listens. VITE_IROH_RELAYS replaces it.
 */
export const PUBLIC_IROH_RELAYS = [
  'wss://use1-1.relay.n0.iroh.link',
  'wss://euc1-1.relay.n0.iroh.link',
  'wss://aps1-1.relay.n0.iroh.link',
  'wss://usw1-1.relay.n0.iroh.link',
];

/** Splits a list of WebSocket URLs, keeping only well-formed ones. */
export function wsUrls(list: string): string[] {
  return list
    .split(',')
    .map((u) => u.trim())
    .filter((u) => /^wss?:\/\/[^\s/]+/.test(u));
}

/** A configured list, or the public one when nothing is configured. */
export function signalList(configured: string | undefined, defaults: string[]): string[] {
  if (configured === undefined || configured.trim() === '') return defaults;
  if (configured.trim() === 'none') return [];
  return wsUrls(configured);
}

/** The scheme, host and port of a WebSocket URL: what the CSP names. */
export function wsOrigin(url: string): string {
  const m = /^(wss?:\/\/[^\s/?#]+)/i.exec(url);
  if (!m) throw new Error(`not a WebSocket URL: "${url}"`);
  return m[1].toLowerCase();
}
