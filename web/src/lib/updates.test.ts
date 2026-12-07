import { describe, expect, it } from 'vitest';
import { applyUpdate, checkForUpdate, isBusy, useUpdate, watchUpdates } from './updates.ts';

const idle = { sending: {}, inbox: [] };
const file = (status: 'offered' | 'receiving' | 'done' | 'bad') => ({
  file: { name: 'a', size: 1, mime: '', store: 's', received: 0, status },
});

/** A stand-in for a service worker, registration or container: events plus a few fields. */
const fake = <T extends object>(fields: T) => Object.assign(new EventTarget(), fields);

describe('updating only when idle', () => {
  it('counts transfers and games as busy', () => {
    expect(isBusy(idle)).toBe(false);
    expect(isBusy(idle, true)).toBe(true);
    expect(isBusy({ ...idle, sending: { peer: 0.4 } })).toBe(true);
    expect(isBusy({ ...idle, inbox: [file('receiving')] })).toBe(true);
    expect(isBusy({ ...idle, inbox: [file('offered')] })).toBe(true);
    expect(isBusy({ ...idle, inbox: [file('done'), file('bad'), {}] })).toBe(false);
    expect(isBusy({ ...idle, game: { phase: 'play' } })).toBe(true);
    expect(isBusy({ ...idle, game: { phase: 'over' } })).toBe(false);
  });

  it('never switches versions while busy, and reloads once the new one is active', () => {
    const sent: unknown[] = [];
    let reloads = 0;
    const waiting = fake({ state: 'installed', postMessage: (m: unknown) => sent.push(m) });
    const reg = fake({ waiting, active: {}, installing: null });
    watchUpdates(
      fake({ controller: {} }) as unknown as ServiceWorkerContainer,
      reg as unknown as ServiceWorkerRegistration,
      () => reloads++,
    );
    expect(useUpdate.getState().ready).toBe(true);

    expect(applyUpdate(true)).toBe(false);
    expect(sent).toEqual([]);
    expect(reloads).toBe(0);

    expect(applyUpdate(false)).toBe(true);
    expect(sent).toEqual([{ type: 'SKIP_WAITING' }]);
    expect(reloads).toBe(0);
    waiting.state = 'activated';
    waiting.dispatchEvent(new Event('statechange'));
    expect(reloads).toBe(1);
  });

  it('offers a version that arrives later, but not the very first install', () => {
    useUpdate.setState({ ready: false });
    const next = fake({ state: 'installing' });
    const reg = fake({ waiting: null, active: null as object | null, installing: next });
    watchUpdates(
      fake({ controller: null }) as unknown as ServiceWorkerContainer,
      reg as unknown as ServiceWorkerRegistration,
    );
    const finish = () => {
      reg.dispatchEvent(new Event('updatefound'));
      next.state = 'installed';
      next.dispatchEvent(new Event('statechange'));
    };
    finish();
    expect(useUpdate.getState().ready).toBe(false);
    reg.active = {};
    finish();
    expect(useUpdate.getState().ready).toBe(true);
  });
});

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
