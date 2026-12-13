import { create } from 'zustand';
import { isMetered } from '../platform/metered.ts';
import { useBloop } from '../store.ts';
import { Throttle } from './throttle.ts';

const MIB = 1024 * 1024;

/** What the screens show: sending is held on a metered connection until the person says go. */
export const usePacing = create<{ holding: boolean; sendAnyway: boolean }>(() => ({
  holding: false,
  sendAnyway: false,
}));

/** "Send anyway": for the rest of this visit. */
export const sendAnyway = (on = true) => usePacing.setState({ sendAnyway: on });

const throttle = new Throttle();

const metered = () => useBloop.getState().pauseMetered && !usePacing.getState().sendAnyway && isMetered();

/**
 * Called before each piece of a file leaves: waits while the connection is metered (and the person
 * has not chosen to send anyway; `stop` ends the wait early), then keeps all sending under the speed cap.
 * Every file and every device shares the one cap.
 */
export async function pace(bytes: number, stop: () => boolean): Promise<void> {
  if (metered()) {
    usePacing.setState({ holding: true });
    try {
      while (metered() && !stop()) await new Promise((r) => setTimeout(r, 250));
    } finally {
      usePacing.setState({ holding: false });
    }
  }
  await throttle.take(bytes, useBloop.getState().capMBps * MIB);
}
