/**
 * Where the desktop app saves received files, and showing one in Explorer or Finder
 * (`desktop/src-tauri/src/native/save_folder.rs`). In a browser `saveLocationApi()` is null.
 */
import { isTauri } from './desktop.ts';

export interface SaveView {
  /** The folder files go to now. */
  folder: string;
  /** True when the person chose it; false means Downloads. */
  custom: boolean;
}

export interface SaveLocationApi {
  get: () => Promise<SaveView>;
  /** Asks for a folder; null if the person cancels. */
  choose: () => Promise<SaveView | null>;
  /** Back to Downloads. */
  reset: () => Promise<SaveView>;
  /** Shows a saved file, or with no path the save folder itself, in the system file manager. */
  reveal: (path?: string) => Promise<void>;
}

export function saveLocationApi(inTauri: boolean = isTauri()): SaveLocationApi | null {
  if (!inTauri) return null;
  const call = async <T>(name: string, args?: Record<string, unknown>) => {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(name, args);
  };
  return {
    get: () => call<SaveView>('save_folder_get'),
    choose: () => call<SaveView | null>('save_folder_choose'),
    reset: () => call<SaveView>('save_folder_reset'),
    reveal: (path) => call<void>('reveal_saved', { path: path ?? null }),
  };
}

/** The system's own words for its file manager, for buttons. */
export const fileManagerName = (): string => {
  const p = navigator.userAgent;
  return /Mac/i.test(p) ? 'Finder' : /Windows/i.test(p) ? 'Explorer' : 'the file manager';
};
