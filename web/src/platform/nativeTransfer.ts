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

/** A file inside a folder the person picked. */
export interface ListedFile {
  path: string;
  /** From the picked folder's own name down, with `/`. */
  relative: string;
  size: number;
}

/** One update about one native transfer (see `desktop/src-tauri/src/native/event.rs`). */
export interface NativeEvent {
  id: string;
  direction: 'send' | 'receive';
  state: 'waiting' | 'active' | 'done' | 'failed' | 'withdrawn' | 'paused' | 'cancelled';
  done: number;
  total: number;
  files: number;
  error: string | null;
  saved: string[];
}

export interface NativeTransfers {
  /**
   * `contact`: the receiver's identity key if they are one of your people; the app then offers
   * from the endpoint their trust allows (Tor only unless Trusted).
   */
  offer(paths: string[], contact?: string): Promise<NativeOffer>;
  /** False if the other side already came for it (or it never existed). */
  withdraw(id: string): Promise<boolean>;
  /** Starts fetching into Downloads; returns the id its events carry. `contact` as for `offer`. */
  accept(ticket: string, contact?: string, into?: string): Promise<string>;
  /**
   * The files inside a picked or dropped folder, each with its path from the folder's own name
   * down (`Trip/day 1/a.jpg`); they can then be offered, hashed and read like picked files.
   */
  list(folder: string): Promise<ListedFile[]>;
  /** Pauses a receive, keeping every full chunk that arrived; false if there is no such receive. */
  pause(id: string): Promise<boolean>;
  /** Resumes a paused receive from what it kept. */
  resume(id: string): Promise<boolean>;
  /** Cancels a send or a receive; the receiving side deletes its partial files. */
  cancel(id: string): Promise<boolean>;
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
  offer: (paths, contact) => invoke('native_offer', { paths, contact: contact ?? null }),
  withdraw: (id) => invoke('native_withdraw', { id }),
  accept: (ticket, contact, into) =>
    invoke('native_accept', { ticket, contact: contact ?? null, into: into ?? null }),
  list: (path) => invoke('native_list', { path }),
  pause: (id) => invoke('native_pause', { id }),
  resume: (id) => invoke('native_resume', { id }),
  cancel: (id) => invoke('native_cancel', { id }),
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
