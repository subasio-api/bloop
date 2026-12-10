import { useSyncExternalStore } from 'react';

import { WINDOW_EVENT } from './tray.ts';

const subscribe = (fn: () => void) => {
  document.addEventListener('visibilitychange', fn);
  // The desktop app's window hidden to the tray (the page itself may not notice).
  addEventListener(WINDOW_EVENT, fn);
  return () => {
    document.removeEventListener('visibilitychange', fn);
    removeEventListener(WINDOW_EVENT, fn);
  };
};

/** Whether the page is on screen. Animations that only decorate stop while it is false. */
export function usePageVisible(): boolean {
  return useSyncExternalStore(
    subscribe,
    () =>
      document.visibilityState !== 'hidden' && document.documentElement.dataset.hidden !== 'true',
    () => true,
  );
}
