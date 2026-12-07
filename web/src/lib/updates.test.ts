import { describe, expect, it } from 'vitest';
import { checkForUpdate } from './updates.ts';

const nav = (registration: object | undefined, onLine = true) => ({
  onLine,
  serviceWorker: {
    getRegistration: async () => registration,
  } as unknown as ServiceWorkerContainer,
});

describe('check for updates', () => {
  it('tells apart offline, unavailable, latest and ready', async () => {
    const update = async () => {};
    expect(await checkForUpdate(nav({ update }, false))).toBe('offline');
    expect(await checkForUpdate(nav(undefined))).toBe('unavailable');
    expect(await checkForUpdate({ onLine: true })).toBe('unavailable');
    expect(await checkForUpdate(nav({ update }))).toBe('latest');
    expect(await checkForUpdate(nav({ update, waiting: {} }))).toBe('ready');
  });

  it('does not throw when the check fails', async () => {
    const update = async () => {
      throw new Error('network');
    };
    expect(await checkForUpdate(nav({ update }))).toBe('unavailable');
  });
});
