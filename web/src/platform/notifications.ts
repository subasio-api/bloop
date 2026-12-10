/** Operating-system notifications and the app badge, on the desktop app and in browsers. */
import { isTauri } from './desktop.ts';
import { isDoNotDisturb } from './tray.ts';

export type Permission = 'granted' | 'denied' | 'default' | 'unsupported';

export async function permission(): Promise<Permission> {
  try {
    if (isTauri()) {
      const n = await import('@tauri-apps/plugin-notification');
      return (await n.isPermissionGranted()) ? 'granted' : 'default';
    }
    return 'Notification' in window ? Notification.permission : 'unsupported';
  } catch {
    return 'unsupported';
  }
}

/** Only ever called from the "Allow notifications" button. */
export async function askPermission(): Promise<Permission> {
  try {
    if (isTauri()) {
      const n = await import('@tauri-apps/plugin-notification');
      return await n.requestPermission();
    }
    return 'Notification' in window ? await Notification.requestPermission() : 'unsupported';
  } catch {
    return 'unsupported';
  }
}

/** Shows an operating-system notification, if it was allowed. Never asks. */
export async function showSystem({ title, body }: { title: string; body?: string }) {
  try {
    // The tray's Do not disturb: nothing from the system (the dot and the list still fill in).
    if (isDoNotDisturb()) return;
    if ((await permission()) !== 'granted') return;
    if (isTauri()) {
      const n = await import('@tauri-apps/plugin-notification');
      n.sendNotification({ title, body });
      return;
    }
    // One tag: a burst replaces itself instead of stacking up.
    const options = { body, tag: 'bloop', icon: '/icon-192.png' };
    // Installed apps and Android only allow notifications through the service worker.
    const worker = await navigator.serviceWorker?.getRegistration();
    if (worker?.active) return await worker.showNotification(title, options);
    const note = new Notification(title, options);
    note.onclick = () => {
      window.focus();
      note.close();
    };
  } catch {
    /* notifications are a nicety */
  }
}

/** The number on the app's icon, where there is one. Zero clears it. */
export function setBadge(count: number) {
  const nav = navigator as Navigator & {
    setAppBadge?: (n: number) => Promise<void>;
    clearAppBadge?: () => Promise<void>;
  };
  void (count ? nav.setAppBadge?.(count) : nav.clearAppBadge?.())?.catch(() => {});
}
