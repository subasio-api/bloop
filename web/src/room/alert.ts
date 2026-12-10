import { addUnread, isAway, noteLine, systemNote, wants, type NoteEvent } from '../lib/notify.ts';
import { senderName, type Device } from '../lib/people.ts';
import { showSystem } from '../platform/notifications.ts';
import { patch, useBloop } from '../store.ts';

/** Something was sent your way: an in-app popup, and a system notification if you're away. */
export function alertMe(e: NoteEvent, device: Device, detail?: string, count = 1) {
  const { notifyLevel, discreet, groups, renames } = useBloop.getState();
  if (!wants(e, notifyLevel)) return;
  const who = senderName(device, groups, renames);
  const tab = e === 'chat' || e === 'mention' ? 'chat' : 'files';
  // Someone at the door already has the Allow banner on screen: no popup on top of it.
  if (e !== 'door')
    patch((s) => ({ toast: { id: (s.toast?.id ?? 0) + 1, text: noteLine(e, who, count), tab } }));
  if (!isAway()) return;
  addUnread();
  void showSystem(systemNote(e, who, detail, discreet, count));
}
