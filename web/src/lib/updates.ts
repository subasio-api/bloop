export type UpdateState = 'latest' | 'ready' | 'offline' | 'unavailable';

export const UPDATE_TEXT: Record<UpdateState, string> = {
  latest: 'You have the latest version.',
  ready: 'A new version is ready. Close bloop and open it again to use it.',
  offline: 'You’re offline. Connect to the internet, then check again.',
  unavailable: 'This copy of bloop can’t check for updates.',
};

/** Asks the service worker to look for a newer web app. */
export async function checkForUpdate(
  nav: Pick<Navigator, 'onLine'> & { serviceWorker?: ServiceWorkerContainer } = navigator,
): Promise<UpdateState> {
  if (!nav.onLine) return 'offline';
  try {
    const reg = await nav.serviceWorker?.getRegistration();
    if (!reg) return 'unavailable';
    await reg.update();
    return reg.installing || reg.waiting ? 'ready' : 'latest';
  } catch {
    return 'unavailable';
  }
}
