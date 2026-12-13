import { create } from 'zustand';
import { roomPath } from '@bloop/shared';
import { codeOf, type SavedRoom } from '../../lib/roomRules.ts';
import { isBusy } from '../../lib/updates.ts';
import { useBloop } from '../../store.ts';
import { current } from '../hooks.ts';
import { go } from '../nav.ts';

/**
 * Switching to another saved room. A room's session is this screen's, so leaving it would drop
 * files still moving: while any are, the switch waits and goes once they are done (or when the
 * person says "Switch now"). With nothing moving it goes at once.
 */
export const useRoomSwitch = create<{ to?: SavedRoom }>(() => ({}));

/** How often a waiting switch looks again (files being prepared are not in the app's state). */
const LOOK_EVERY_MS = 500;

const busyNow = () => isBusy(useBloop.getState(), current.mesh?.transferring());

let timer: ReturnType<typeof setInterval> | undefined;

function stopWaiting() {
  if (timer !== undefined) clearInterval(timer);
  timer = undefined;
}

function goNow(to: SavedRoom) {
  stopWaiting();
  useRoomSwitch.setState({ to: undefined });
  go(roomPath(codeOf(to)));
}

/** Goes to `to`, now or once no file is moving. Returns whether it went at once. */
export function switchRoom(to: SavedRoom, busy: () => boolean = busyNow): boolean {
  stopWaiting();
  if (!busy()) {
    goNow(to);
    return true;
  }
  useRoomSwitch.setState({ to });
  timer = setInterval(() => {
    if (!busy()) goNow(to);
  }, LOOK_EVERY_MS);
  return false;
}

/** "Switch now": goes even though files are moving (they stop). */
export const switchNow = () => {
  const { to } = useRoomSwitch.getState();
  if (to) goNow(to);
};

/** "Stay": the waiting switch is called off. */
export const stay = () => {
  stopWaiting();
  useRoomSwitch.setState({ to: undefined });
};
