import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const went: string[] = [];
vi.mock('../nav.ts', () => ({ go: (path: string) => void went.push(path) }));

const { stay, switchNow, switchRoom, useRoomSwitch } = await import('./roomSwitch.ts');

const kitchen = { roomId: '42', password: 'apple-river', roomSecret: 'k', name: 'Kitchen', usedAt: 1 };

describe('switching rooms (H2)', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    went.length = 0;
  });
  afterEach(() => {
    stay();
    vi.useRealTimers();
  });

  it('goes at once when no file is moving', () => {
    expect(switchRoom(kitchen, () => false)).toBe(true);
    expect(went).toEqual(['/r/42#apple-river.k']);
    expect(useRoomSwitch.getState().to).toBeUndefined();
  });

  it('waits while files are moving, then goes once they are done', () => {
    let busy = true;
    expect(switchRoom(kitchen, () => busy)).toBe(false);
    expect(useRoomSwitch.getState().to).toBe(kitchen);
    vi.advanceTimersByTime(5_000);
    expect(went).toEqual([]);
    busy = false;
    vi.advanceTimersByTime(1_000);
    expect(went).toEqual(['/r/42#apple-river.k']);
    expect(useRoomSwitch.getState().to).toBeUndefined();
    vi.advanceTimersByTime(5_000);
    expect(went).toHaveLength(1);
  });

  it('"Switch now" goes anyway, and "Stay" calls it off', () => {
    switchRoom(kitchen, () => true);
    switchNow();
    expect(went).toEqual(['/r/42#apple-river.k']);

    let busy = true;
    switchRoom(kitchen, () => busy);
    stay();
    busy = false;
    vi.advanceTimersByTime(5_000);
    expect(went).toHaveLength(1);
    expect(useRoomSwitch.getState().to).toBeUndefined();
  });
});
