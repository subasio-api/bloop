import { create } from 'zustand';
import type { InboxItem } from '../store.ts';

export type UpdateState = 'latest' | 'ready' | 'offline' | 'unavailable';

export const UPDATE_TEXT: Record<UpdateState, string> = {
  latest: 'You have the latest version.',
  ready: 'There’s a new version. An Update button appears once it has downloaded.',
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

/** A transfer or a game is under way, so reloading now would break it. */
export function isBusy(
  s: {
    sending: Record<string, number>;
    inbox: Pick<InboxItem, 'file'>[];
    game?: { phase: string };
  },
  /** Files being prepared or queued for a connected device (`Mesh.transferring`). */
  queued = false,
): boolean {
  return (
    queued ||
    Object.keys(s.sending).length > 0 ||
    s.inbox.some((i) => i.file?.status === 'receiving' || i.file?.status === 'offered') ||
    (s.game !== undefined && s.game.phase !== 'over')
  );
}

export const useUpdate = create<{ ready: boolean; later: boolean }>(() => ({
  ready: false,
  later: false,
}));

let registration: ServiceWorkerRegistration | undefined;
let reloadPage = () => location.reload();

const offer = () => useUpdate.setState({ ready: true, later: false });

/** Watches for a new version that has downloaded and is waiting to take over. */
export function watchUpdates(
  container: ServiceWorkerContainer,
  reg: ServiceWorkerRegistration,
  reload = reloadPage,
) {
  registration = reg;
  reloadPage = reload;
  // With no active worker this is the first install, not an update.
  if (reg.waiting && reg.active) offer();
  reg.addEventListener('updatefound', () => {
    const next = reg.installing;
    next?.addEventListener('statechange', () => {
      if (next.state === 'installed' && reg.active) offer();
    });
  });
  // Another tab may take the update. This one is not reloaded under the person's feet: it offers too.
  let controlled = Boolean(container.controller);
  container.addEventListener('controllerchange', () => {
    if (controlled) offer();
    controlled = true;
  });
}

/** Switches to the new version and reloads. Does nothing, and returns false, while busy. */
export function applyUpdate(busy: boolean): boolean {
  if (busy) return false;
  const next = registration?.waiting;
  if (!next) {
    reloadPage();
    return true;
  }
  next.addEventListener('statechange', () => {
    if (next.state === 'activated') reloadPage();
  });
  next.postMessage({ type: 'SKIP_WAITING' });
  return true;
}

/** Registers the service worker. The dev server has none, so there it only picks up an existing one. */
export async function initUpdates() {
  // The desktop app is served from disk and has its own updater.
  if (import.meta.env.VITE_TAURI === '1') return;
  const container = navigator.serviceWorker;
  if (!container) return;
  try {
    const reg = import.meta.env.PROD
      ? await container.register('/sw.js')
      : await container.getRegistration();
    if (reg) watchUpdates(container, reg);
  } catch {
    // Blocked (private window, strict settings): bloop works, it just isn't kept offline.
  }
}
