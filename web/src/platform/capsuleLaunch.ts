import { patch } from '../store.ts';
import type { CapsuleOpened, DesktopPeople } from './desktopContacts.ts';

/**
 * Desktop app: a `.beam` Capsule double-clicked (item 28) is opened into Downloads, and the person
 * is told. At launch it waits until the app knows who your people are (a Capsule opens only with
 * a contact's key); a second launch while the app runs opens it at once.
 */

/** The words for a Capsule that opened. */
export const openedText = (opened: CapsuleOpened): string =>
  `Capsule opened: saved ${opened.saved.length} file${opened.saved.length === 1 ? '' : 's'} to Downloads.`;

let toastId = 0;

/** Opens the Capsule waiting in the app, if any, and says what happened. */
export async function openWaitingCapsule(api: DesktopPeople, say: (text: string) => void): Promise<void> {
  try {
    const opened = await api.openPendingCapsule();
    if (opened) say(openedText(opened));
  } catch (e) {
    say(`That Capsule didn’t open: ${String(e)}`);
  }
}

const toast = (text: string) => patch({ toast: { id: ++toastId, text, tab: 'files' } });

/** Starts listening; `handedOver` settles once the app has been given your people. */
export function startCapsuleLaunch(
  api: DesktopPeople,
  handedOver: Promise<unknown>,
  say: (text: string) => void = toast,
): () => void {
  void handedOver.then(() => openWaitingCapsule(api, say));
  return api.onCapsuleFile(() => void openWaitingCapsule(api, say));
}
