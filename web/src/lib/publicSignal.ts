// The public Nostr relays and WebSocket trackers a production build signals through beside the
// Worker (item 66). The CSP names exactly these hosts (`csp.ts`), so a build can reach no others.
// VITE_NOSTR_RELAYS and VITE_TRACKERS replace a list (wss:// URLs separated by commas); "none" empties it.

export const PUBLIC_NOSTR_RELAYS = ['wss://relay.damus.io', 'wss://nos.lol', 'wss://relay.primal.net'];
export const PUBLIC_TRACKERS = ['wss://tracker.openwebtorrent.com', 'wss://tracker.webtorrent.dev'];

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
