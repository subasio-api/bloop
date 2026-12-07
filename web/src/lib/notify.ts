// "You have a bloop!": which events notify, what the words are, and how they reach you.
// Everything is local: nothing about a notification leaves this device.
import { isTauri } from './desktop.ts';

export type NoteEvent = 'file' | 'text' | 'request' | 'chat' | 'mention' | 'door';
export type NotifyLevel = 'all' | 'limited' | 'none';

export const TITLE = 'You have a bloop!';

/** Limited: only things sent to you. Plain chat counts only when it names you ("mention"). */
export const wants = (e: NoteEvent, level: NotifyLevel): boolean =>
  level === 'all' || (level === 'limited' && e !== 'chat');

const WHAT: Record<NoteEvent, string> = {
  file: 'sent you a file',
  text: 'sent you text to copy',
  request: 'asked you for a file',
  chat: 'wrote in chat',
  mention: 'mentioned you in chat',
  door: 'wants to join your room',
};

/** The in-app line: who and what. */
export const noteLine = (e: NoteEvent, who: string) => `${who} ${WHAT[e]}`;

/**
 * What the operating system may show, possibly on a lock screen. Discreet says nothing but the title.
 * `detail` is a file name or chat message; copyable text is never passed in (it may be a password).
 */
export function systemNote(
  e: NoteEvent,
  who: string,
  detail: string | undefined,
  discreet: boolean,
): { title: string; body?: string } {
  if (discreet) return { title: TITLE };
  const line = noteLine(e, who);
  return { title: TITLE, body: detail ? `${line}: ${detail.slice(0, 120)}` : line };
}

/** Nobody is looking: the tab is hidden, or the desktop window is behind something else. */
export const isAway = () =>
  document.visibilityState === 'hidden' || (isTauri() && !document.hasFocus());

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

let unread = 0;

function showUnread() {
  document.title = unread ? `(${unread}) bloop` : 'bloop';
  const nav = navigator as Navigator & {
    setAppBadge?: (n: number) => Promise<void>;
    clearAppBadge?: () => Promise<void>;
  };
  void (unread ? nav.setAppBadge?.(unread) : nav.clearAppBadge?.())?.catch(() => {});
}

/** Counts something that arrived while you were away, in the tab title and the app badge. */
export function addUnread() {
  unread++;
  showUnread();
}

/** Call once at startup: coming back clears the count. */
export function initNotify() {
  const back = () => {
    if (isAway() || !unread) return;
    unread = 0;
    showUnread();
  };
  addEventListener('visibilitychange', back);
  addEventListener('focus', back);
}
