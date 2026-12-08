import { create } from 'zustand';
import { isTauri } from '../platform/desktop.ts';
import { deviceKind, isIOS, isInstalled } from '../platform/device.ts';

/** Chromium's install offer (not in the TypeScript DOM types). */
interface InstallPrompt extends Event {
  prompt(): Promise<unknown>;
}

export const useInstall = create<{ prompt?: InstallPrompt; done: boolean }>(() => ({
  done: false,
}));

/** `prompt`: the browser can install it for us. `guide`: iOS, where only the person can. */
export function installWay(s: {
  installed: boolean;
  ios: boolean;
  canPrompt: boolean;
}): 'prompt' | 'guide' | undefined {
  if (s.installed) return undefined;
  if (s.canPrompt) return 'prompt';
  return s.ios ? 'guide' : undefined;
}

export function useInstallWay() {
  const { prompt, done } = useInstall();
  return installWay({
    installed: done || isTauri() || isInstalled(),
    ios: isIOS(deviceKind()),
    canPrompt: prompt !== undefined,
  });
}

/** Shows the browser's own install question. Each offer from the browser works only once. */
export function promptInstall() {
  const { prompt } = useInstall.getState();
  useInstall.setState({ prompt: undefined });
  void prompt?.prompt().catch(() => {});
}

/** Must run at startup: the browser may make its offer before any screen is drawn. */
export function initInstall() {
  addEventListener('beforeinstallprompt', (e) => {
    e.preventDefault();
    useInstall.setState({ prompt: e as InstallPrompt });
  });
  addEventListener('appinstalled', () => useInstall.setState({ prompt: undefined, done: true }));
}
