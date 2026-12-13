import { describe, expect, it, vi } from 'vitest';
import type { DesktopPeople } from './desktopContacts.ts';
import { openedText, startCapsuleLaunch } from './capsuleLaunch.ts';

const fakeApi = (pending: () => Promise<{ from: string; saved: string[] } | null>) => {
  let ping = () => {};
  const api = {
    openPendingCapsule: vi.fn(pending),
    onCapsuleFile: vi.fn((fn: () => void) => {
      ping = fn;
      return () => {};
    }),
  } as unknown as DesktopPeople;
  return { api, secondLaunch: () => ping() };
};

describe('a double-clicked Capsule', () => {
  it('says how many files were saved', () => {
    expect(openedText({ from: 'a', saved: ['x'] })).toBe('Capsule opened: saved 1 file to Downloads.');
    expect(openedText({ from: 'a', saved: ['x', 'y'] })).toContain('2 files');
  });

  it('waits for your people at launch, then opens', async () => {
    const { api } = fakeApi(async () => ({ from: 'a', saved: ['x', 'y'] }));
    const say = vi.fn();
    let handOver = () => {};
    startCapsuleLaunch(api, new Promise<void>((done) => (handOver = done)), say);
    await Promise.resolve();
    expect(api.openPendingCapsule).not.toHaveBeenCalled();
    handOver();
    await vi.waitFor(() => expect(say).toHaveBeenCalledWith('Capsule opened: saved 2 files to Downloads.'));
  });

  it('opens at once when a second launch brings one, and says nothing when none waits', async () => {
    const answers = [null, { from: 'a', saved: ['x'] }];
    const { api, secondLaunch } = fakeApi(async () => answers.shift() ?? null);
    const say = vi.fn();
    startCapsuleLaunch(api, Promise.resolve(), say);
    await vi.waitFor(() => expect(api.openPendingCapsule).toHaveBeenCalledTimes(1));
    expect(say).not.toHaveBeenCalled();
    secondLaunch();
    await vi.waitFor(() => expect(say).toHaveBeenCalledTimes(1));
  });

  it('reports a Capsule that will not open', async () => {
    const { api } = fakeApi(async () => {
      throw new Error('not yours');
    });
    const say = vi.fn();
    startCapsuleLaunch(api, Promise.resolve(), say);
    await vi.waitFor(() => expect(say).toHaveBeenCalledWith(expect.stringContaining('not yours')));
  });
});
