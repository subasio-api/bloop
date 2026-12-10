/**
 * Real file paths on the desktop app: the native picker and drag-and-drop hand back paths, not
 * `File` objects, so the Rust side can read them from disk and no file bytes enter the webview.
 * In a browser every function here says "not available" (null or a no-op); nothing changes there.
 */
import { isTauri } from './desktop.ts';

export interface NativeEntry {
  /** Absolute path on this computer. */
  path: string;
  /** Last piece of the path, for showing to the person. */
  name: string;
  /** Bytes for a file; 0 for a folder (its listing is made when it is sent). */
  size: number;
  isDirectory: boolean;
}

export type NativeDragEvent =
  | { type: 'enter'; paths: string[] }
  | { type: 'over' }
  | { type: 'drop'; paths: string[] }
  | { type: 'leave' };

/** The three Tauri calls this module needs, so tests can stand in for them. */
export interface NativeApi {
  open(options: { multiple: boolean; directory: boolean }): Promise<string[] | null>;
  stat(path: string): Promise<{ size: number; isDirectory: boolean }>;
  onDragDrop(handler: (event: NativeDragEvent) => void): Promise<() => void>;
}

/** The last piece of a path written with either kind of slash, ignoring a trailing slash. */
export function baseName(path: string): string {
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/** Describes each path once, in the order given. A path that can't be read is skipped. */
export async function describePaths(api: NativeApi, paths: string[]): Promise<NativeEntry[]> {
  const out: NativeEntry[] = [];
  for (const path of new Set(paths)) {
    try {
      const info = await api.stat(path);
      out.push({
        path,
        name: baseName(path),
        size: info.isDirectory ? 0 : info.size,
        isDirectory: info.isDirectory,
      });
    } catch {
      // Gone or unreadable between the pick and now: the rest still go.
    }
  }
  return out;
}

const tauriApi = (): NativeApi => ({
  async open(options) {
    // Rust opens the picker so it knows what was chosen: only those paths (and dropped ones)
    // can be offered, whatever the page asks for. Always several at once; [] if cancelled.
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<string[]>('native_pick', { directory: options.directory });
  },
  async stat(path) {
    // Asked of Rust, which answers only for picked and dropped paths: the page itself has no
    // file system access beyond the file a person chooses in the Save dialog.
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<{ size: number; isDirectory: boolean }>('native_stat', { path });
  },
  async onDragDrop(handler) {
    const { getCurrentWebview } = await import('@tauri-apps/api/webview');
    return getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === 'enter' || p.type === 'drop') handler({ type: p.type, paths: p.paths });
      else if (p.type === 'over') handler({ type: 'over' });
      else handler({ type: 'leave' });
    });
  },
});

/** True when files come as paths (the desktop app), false when they come as `File` objects. */
export const hasNativeFiles = (): boolean => isTauri();

/**
 * Opens the system file (or folder) picker. Returns null in a browser, and an empty list if the
 * person cancels.
 */
export async function pickNativeFiles(
  options: { directory?: boolean } = {},
  api: NativeApi | null = isTauri() ? tauriApi() : null,
): Promise<NativeEntry[] | null> {
  if (!api) return null;
  const paths = await api.open({ multiple: true, directory: options.directory ?? false });
  return describePaths(api, paths ?? []);
}

export interface NativeDropHandlers {
  /** Files are being dragged over the window (true) or left it (false). */
  hover?: (over: boolean) => void;
  drop: (entries: NativeEntry[]) => void;
}

/**
 * Listens for files dropped on the window and gives their paths. Returns a function that stops
 * listening, or null in a browser (where `File` drops are handled as before).
 */
export async function watchNativeDrops(
  handlers: NativeDropHandlers,
  api: NativeApi | null = isTauri() ? tauriApi() : null,
): Promise<(() => void) | null> {
  if (!api) return null;
  return api.onDragDrop((event) => {
    if (event.type === 'enter') handlers.hover?.(true);
    else if (event.type === 'leave') handlers.hover?.(false);
    else if (event.type === 'drop') {
      handlers.hover?.(false);
      if (event.paths.length) void describePaths(api, event.paths).then(handlers.drop);
    }
  });
}
