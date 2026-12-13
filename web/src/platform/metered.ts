/** Whether this device is on a connection that may cost money or that the person asked to spare. */

interface NetworkInfo extends EventTarget {
  type?: string;
  saveData?: boolean;
}

const info = (): NetworkInfo | undefined => (navigator as unknown as { connection?: NetworkInfo }).connection;

/**
 * Mobile data, or the browser's data saver. Only Chromium on Android and some desktops say so (the
 * Network Information API); elsewhere nothing says, so this is false.
 */
export const isMetered = (): boolean => {
  const c = info();
  return c?.type === 'cellular' || c?.saveData === true;
};

/** Calls `cb` when the connection's kind changes; returns how to stop. */
export function onMeteredChange(cb: () => void): () => void {
  const c = info();
  c?.addEventListener('change', cb);
  return () => c?.removeEventListener('change', cb);
}
