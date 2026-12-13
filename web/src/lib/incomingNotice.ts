// A saved person starts knocking (they wait for you in your 1-on-1, or have files queued for you):
// while nobody is looking (the tab hidden, the desktop app in the tray) it counts as unread (tab title,
// app badge, the tray's dot) and, if allowed, the system shows a notification. People shows Incoming.
import { showSystem } from '../platform/notifications.ts';
import { useBloop } from '../store.ts';
import { onIncoming } from '../transport/presenceStatus.ts';
import { getContact } from './contacts.ts';
import { addUnread, isAway, systemNote, wants } from './notify.ts';

/** Call once at startup, after presence starts. Returns the unsubscribe. */
export function startIncomingNotice(): () => void {
  return onIncoming((key) => {
    void getContact(key)
      .then((c) => {
        const s = useBloop.getState();
        if (!c || !wants('incoming', s.notifyLevel) || !isAway()) return;
        addUnread();
        void showSystem(systemNote('incoming', c.name, undefined, s.discreet));
      })
      // Contacts unreadable: no notification, People still shows Incoming.
      .catch((e) => console.warn('bloop: incoming notice', e));
  });
}
