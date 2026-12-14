/**
 * The desktop app's LAN Boost (Rust, `desktop/src-tauri/src/native/boost/`): it makes its Nearby
 * Wi-Fi network and serves a small web page there, so a phone with only a browser sends and gets
 * files at Wi-Fi speed. A web page can't serve anything, so in a browser `boostLink()` is null.
 */
import { isTauri } from './desktop.ts';

/** Boost as the app reports it. The links hold the session's secret: shown, never sent. */
export interface BoostView {
  on: boolean;
  ssid: string | null;
  password: string | null;
  /** Text of the Wi-Fi QR code (join the computer's network). */
  wifi: string | null;
  /** The page's link on that network. */
  link: string | null;
  /** The page's link on the shared Wi-Fi, where it lets devices see each other. */
  lan: string | null;
  /** Why there is no Nearby network, if there isn't. */
  note: string | null;
}

export type BoostEvent =
  { kind: 'received'; name: string; path: string } | { kind: 'fetching'; file: number };

export interface BoostLink {
  start(): Promise<BoostView>;
  stop(): Promise<BoostView>;
  status(): Promise<BoostView>;
  /** Offers picked paths to the phone (in place of an earlier offer). */
  offer(paths: string[]): Promise<{ bytes: number }>;
  listen(handler: (e: BoostEvent) => void): Promise<() => void>;
}

const invoke = async <T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> => {
  const core = await import('@tauri-apps/api/core');
  return core.invoke<T>(cmd, args);
};

const tauri: BoostLink = {
  start: () => invoke('boost_start'),
  stop: () => invoke('boost_stop'),
  status: () => invoke('boost_status'),
  offer: (paths) => invoke('boost_offer', { paths }),
  async listen(handler) {
    const { listen } = await import('@tauri-apps/api/event');
    return listen<BoostEvent>('bloop-boost', (e) => handler(e.payload));
  },
};

/** The app's Boost, or null in a browser. */
export const boostLink = (): BoostLink | null => (isTauri() ? tauri : null);
