// The moment a page goes away, for goodbyes sent over a WebSocket. Firefox closes a page's sockets
// before `pagehide`, so a send there never leaves (Chromium still sends it); at `beforeunload` the
// socket is still open in both. Some leaves have no `beforeunload` (a phone switching tabs, Safari
// putting the page in the back/forward cache), so `pagehide` says it where `beforeunload` didn't.

/** How long a page still here after `beforeunload` waits before taking it that the leave was cancelled. */
export const STAY_MS = 2_000;

/**
 * Calls `leave` once as the page goes away, and `back` when it turns out it didn't (a cancelled leave)
 * or it returns from the back/forward cache, so a goodbye can be followed by a hello. Returns a stop.
 */
export function onLeaving(leave: () => void, back: () => void): () => void {
  let left = false;
  let stay: ReturnType<typeof setTimeout> | undefined;
  const go = () => {
    if (left) return;
    left = true;
    leave();
  };
  const returned = () => {
    clearTimeout(stay);
    stay = undefined;
    if (!left) return;
    left = false;
    back();
  };
  const onBeforeUnload = () => {
    go();
    // A page that really goes away runs no more timers.
    clearTimeout(stay);
    stay = setTimeout(returned, STAY_MS);
  };
  const onPageHide = () => {
    clearTimeout(stay);
    stay = undefined;
    go();
  };
  const onPageShow = (ev: Event) => {
    if ((ev as PageTransitionEvent).persisted) returned();
  };
  addEventListener('beforeunload', onBeforeUnload);
  addEventListener('pagehide', onPageHide);
  addEventListener('pageshow', onPageShow);
  return () => {
    clearTimeout(stay);
    removeEventListener('beforeunload', onBeforeUnload);
    removeEventListener('pagehide', onPageHide);
    removeEventListener('pageshow', onPageShow);
  };
}
