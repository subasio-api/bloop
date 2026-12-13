// "You have a bloop!": which events notify, what the words are, and what is unread.
// Everything is local: nothing about a notification leaves this device.
import { isTauri } from '../platform/desktop.ts';
import { setBadge } from '../platform/notifications.ts';
import { setTrayUnread } from '../platform/tray.ts';

/** `approval`: files offered that wait for your Accept (they are not on this device yet).
 *  `incoming`: a saved person knocks (waits in your 1-on-1, or has files queued for you). */
export type NoteEvent = 'file' | 'text' | 'request' | 'chat' | 'mention' | 'door' | 'approval' | 'incoming';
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
  approval: 'wants to send you a file',
  incoming: 'is waiting for you in your 1-on-1',
};

/** The in-app line: who and what. `count` is how many files an approval is for. */
export const noteLine = (e: NoteEvent, who: string, count = 1) =>
  e === 'approval' && count > 1 ? `${who} wants to send you ${count} files` : `${who} ${WHAT[e]}`;

/**
 * What the operating system may show, possibly on a lock screen. Discreet says nothing but the title.
 * `detail` is a file name or chat message; copyable text is never passed in (it may be a password).
 */
export function systemNote(
  e: NoteEvent,
  who: string,
  detail: string | undefined,
  discreet: boolean,
  count = 1,
): { title: string; body?: string } {
  if (discreet) return { title: TITLE };
  const line = noteLine(e, who, count);
  // One file named after the line; several are counted in it already.
  return { title: TITLE, body: detail && count === 1 ? `${line}: ${detail.slice(0, 120)}` : line };
}

/** Nobody is looking: the tab is hidden, or the desktop window is behind something else. */
export const isAway = () =>
  document.visibilityState === 'hidden' || (isTauri() && !document.hasFocus());

let unread = 0;

function showUnread() {
  document.title = unread ? `(${unread}) bloop` : 'bloop';
  setBadge(unread);
  setTrayUnread(unread > 0);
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
