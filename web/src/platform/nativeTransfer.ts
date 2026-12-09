/**
 * The desktop app's own file transfer (Rust, over iroh): offer picked paths, fetch an accepted
 * offer into Downloads, and read a picked file for the old path. The webview only ever sees paths,
 * tickets and counts. In a browser `nativeTransfers()` is null, so nothing here runs there.
 */
import { isTauri } from './desktop.ts';

/** An offer made in Rust. `ticket` goes to the other app only, inside the room's encrypted channel. */
export interface NativeOffer {
  id: string;
  ticket: string;
  files: number;
  folders: number;
  bytes: number;
}

/** One update about one native transfer (see `desktop/src-tauri/src/native/event.rs`). */
export interface NativeEvent {
  id: string;
  direction: 'send' | 'receive';
  state: 'waiting' | 'active' | 'done' | 'failed' | 'withdrawn';
  done: number;
  total: number;
  files: number;
  error: string | null;
  saved: string[];
}

export interface NativeTransfers {
  offer(paths: string[]): Promise<NativeOffer>;
  /** False if the other side already came for it (or it never existed). */
  withdraw(id: string): Promise<boolean>;
  /** Starts fetching into Downloads; returns the id its events carry. */
  accept(ticket: string): Promise<string>;
  /** A picked file's BLAKE3 hash, as the webview's own hash of a `File` gives it. */
  hash(path: string): Promise<string>;
  /** Up to `len` bytes of a picked file from `offset` (fewer only at its end). */
  read(path: string, offset: number, len: number): Promise<Uint8Array>;
  /** Hears every native transfer's updates; returns a function that stops listening. */
  listen(handler: (e: NativeEvent) => void): Promise<() => void>;
}

const invoke = async <T>(cmd: string, args: Record<string, unknown>): Promise<T> => {
  const core = await import('@tauri-apps/api/core');
  return core.invoke<T>(cmd, args);
};

const tauri: NativeTransfers = {
  offer: (paths) => invoke('native_offer', { paths }),
  withdraw: (id) => invoke('native_withdraw', { id }),
  accept: (ticket) => invoke('native_accept', { ticket }),
  hash: (path) => invoke('native_hash', { path }),
  read: async (path, offset, len) =>
    new Uint8Array(await invoke<ArrayBuffer>('native_read', { path, offset, len })),
  async listen(handler) {
    const { listen } = await import('@tauri-apps/api/event');
    return listen<NativeEvent>('native-transfer', (e) => handler(e.payload));
  },
};

/** The app's native transfers, or null in a browser. */
export const nativeTransfers = (): NativeTransfers | null => (isTauri() ? tauri : null);
