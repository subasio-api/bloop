/**
 * The desktop tray (`desktop/src-tauri/src/tray.rs`, `tray_state.rs`): tells it what is unread and
 * how far the files coming in are, hears whether the window is on screen (hidden to the tray, the
 * room's decoration stops) and whether Do not disturb is on. A browser has no tray: all of it is
 * a no-op there.
 */
import { useBloop, type InboxItem } from '../store.ts';
import { isTauri } from './desktop.ts';

/** Percent (0–100) of the files being received now, or null when none are. */
export function receivingPercent(inbox: InboxItem[]): number | null {
  let active = 0;
  let size = 0;
  let got = 0;
  for (const { file } of inbox) {
    if (file?.status !== 'receiving' || file.paused) continue;
    active++;
    size += file.size;
    got += Math.min(file.received, file.size);
  }
  if (active === 0) return null;
  return size === 0 ? 0 : Math.floor((got / size) * 100);
}

export const WINDOW_EVENT = 'bloop-window-visible';

let unread = false;
let sent = '';
let dnd = false;

/** True while the tray's Do not disturb is on: no system notifications. */
export const isDoNotDisturb = () => dnd;

function push() {
  const receiving = receivingPercent(useBloop.getState().inbox);
  const key = `${unread}|${receiving}`;
  if (key === sent || !isTauri()) return;
  sent = key;
  void import('@tauri-apps/api/core')
    .then(({ invoke }) => invoke('tray_report', { unread, receiving }))
    .catch(() => {});
}

/** Something arrived while nobody was looking (or that was cleared). */
export function setTrayUnread(on: boolean) {
  unread = on;
  push();
}

/** Whether the window is on screen; a hidden one stops decorative motion (see `visible.ts`). */
export function setWindowVisible(visible: boolean) {
  document.documentElement.dataset.hidden = visible ? 'false' : 'true';
  dispatchEvent(new Event(WINDOW_EVENT));
}

/** Call once at startup. */
export async function initTray() {
  if (!isTauri()) return;
  try {
    const [{ listen }, { invoke }] = await Promise.all([
      import('@tauri-apps/api/event'),
      import('@tauri-apps/api/core'),
    ]);
    useBloop.subscribe(push);
    await listen<boolean>('window-visible', (e) => setWindowVisible(e.payload));
    // Started by the login entry, the window was never shown: no event will come for that.
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    setWindowVisible(await getCurrentWindow().isVisible());
    await listen<boolean>('tray-dnd', (e) => (dnd = e.payload));
    dnd = await invoke<boolean>('tray_dnd');
  } catch {
    /* no tray: nothing to tell */
  }
}
