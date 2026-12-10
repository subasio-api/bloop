/**
 * The desktop app's Nearby link (Rust, `desktop/src-tauri/src/native/nearby/`): one app makes its
 * own Wi-Fi network and shows a join code; the other joins it with that code, and the two send
 * files over that link with no other network. A web page can't make or join a Wi-Fi network, so in
 * a browser `nearbyLink()` is null.
 */
import { isTauri } from './desktop.ts';
import type { NativeOffer } from './nativeTransfer.ts';

/** What a Nearby join code starts with (`net/src/nearby_code.rs`). */
export const NEARBY_PREFIX = 'BLOOPN1';

/** True if `text` (scanned or pasted) is a Nearby join code rather than some other code. */
export const isNearbyCode = (text: string): boolean => text.trim().toUpperCase().startsWith(NEARBY_PREFIX);

/** The session, as the app reports it. */
export interface LinkView {
  role: 'off' | 'hosting' | 'joined';
  ssid: string | null;
  password: string | null;
  /** The host's join code, for its QR code. It holds secrets: shown, never sent. */
  code: string | null;
  /** Once paired: the 6-digit number both screens show. */
  safety: string | null;
  /** Joining side: the network it goes back to afterwards. */
  previous: string | null;
}

export type NearbyEvent =
  | { kind: 'linked'; safety: string }
  | { kind: 'offer'; ticket: string; files: number; folders: number; bytes: number }
  | { kind: 'ended'; error: string | null };

export interface NearbyLink {
  /** Makes the network and the join code. */
  host(): Promise<LinkView>;
  /** Joins the network in a code, then reaches and pairs with its host. */
  join(code: string): Promise<LinkView>;
  /** Ends the link: the network goes down, or this device goes back to its own network. */
  end(): Promise<LinkView>;
  status(): Promise<LinkView>;
  /** Offers picked paths to the linked device; progress comes as native transfer events. */
  offer(paths: string[]): Promise<NativeOffer>;
  /** Fetches an offer the person accepted into Downloads; returns the id its events carry. */
  accept(ticket: string): Promise<string>;
  listen(handler: (e: NearbyEvent) => void): Promise<() => void>;
}

const invoke = async <T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
  const core = await import('@tauri-apps/api/core');
  return core.invoke<T>(cmd, args);
};

const tauri: NearbyLink = {
  host: () => invoke('nearby_start'),
  // A code is upper-case letters and digits only; a hand-typed one may not be.
  join: (code) => invoke('nearby_join', { code: code.trim().toUpperCase() }),
  end: () => invoke('nearby_stop'),
  status: () => invoke('nearby_status'),
  offer: (paths) => invoke('nearby_offer', { paths }),
  accept: (ticket) => invoke('nearby_accept', { ticket }),
  async listen(handler) {
    const { listen } = await import('@tauri-apps/api/event');
    return listen<NearbyEvent>('bloop-nearby', (e) => handler(e.payload));
  },
};

/** The app's Nearby link, or null in a browser. */
export const nearbyLink = (): NearbyLink | null => (isTauri() ? tauri : null);
