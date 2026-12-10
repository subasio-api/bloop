/**
 * Launch at login, desktop app only (`desktop/src-tauri/src/autostart.rs`). The system holds the
 * on/off answer; Rust remembers whether the first-run explanation was shown. In a browser
 * `autostartApi()` is null and nothing about it appears.
 */
import { isTauri } from './desktop.ts';

export interface AutostartStatus {
  enabled: boolean;
  /** The first-run explanation hasn't been seen. */
  explain: boolean;
}

export interface AutostartApi {
  status: () => Promise<AutostartStatus>;
  set: (on: boolean) => Promise<void>;
  explained: () => Promise<void>;
}

export function autostartApi(inTauri: boolean = isTauri()): AutostartApi | null {
  if (!inTauri) return null;
  const call = async <T>(name: string, args?: Record<string, unknown>) => {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(name, args);
  };
  return {
    status: () => call<AutostartStatus>('autostart_status'),
    set: (on) => call<void>('autostart_set', { on }),
    explained: () => call<void>('autostart_explained'),
  };
}
