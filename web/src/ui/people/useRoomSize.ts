import { useEffect, useState, useSyncExternalStore } from 'react';

/** The room's measured element and width. */
export function useWidth() {
  // The scene only exists once someone is here, so the element arrives (and is measured) later.
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    if (!el) return;
    const read = () => {
      const next = Math.round(el.getBoundingClientRect().width);
      // A hidden tab measures 0: keep the last width so the desks don't leave and walk in again.
      if (next) setW(next);
    };
    read();
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [el]);
  return [el, setEl, w] as const;
}

const onResize = (changed: () => void) => {
  window.addEventListener('resize', changed);
  return () => window.removeEventListener('resize', changed);
};
/**
 * The tallest the room may be so the send bar and the top of the feed share its screen: the window
 * minus everything else in the side-by-side desktop layout. It follows the window only, so opening
 * a panel never re-grids the furniture. 0 means keep the room compact (phones and tablets).
 */
const roomHeight = () => (window.innerWidth >= 1024 ? Math.max(336, window.innerHeight - 420) : 0);

export const useMaxHeight = () => useSyncExternalStore(onResize, roomHeight);
