import { EMPTY_MS } from '@bloop/shared';
import { describe, expect, it } from 'vitest';
import { storedHostMemory } from './hostMemory.ts';

function fakeStorage(): Storage {
  const m = new Map<string, string>();
  return {
    get length() {
      return m.size;
    },
    clear: () => m.clear(),
    getItem: (k) => m.get(k) ?? null,
    key: (i) => [...m.keys()][i] ?? null,
    removeItem: (k) => void m.delete(k),
    setItem: (k, v) => void m.set(k, String(v)),
  };
}

const state = { token: 'tok', approved: ['B', 'C'], fails: 1, locked: true, rotations: [999_000] };

describe('the host memory on the device', () => {
  it('is kept under the topic, and forgotten after the room sat empty', () => {
    const store = fakeStorage();
    let t = 1_000_000;
    const mem = storedHostMemory(
      'topic1',
      () => store,
      () => t,
    );
    mem.save(state);
    expect(store.key(0)).toBe('bloop-room:topic1');
    expect(store.getItem('bloop-room:topic1')).not.toContain('tiger');
    t += EMPTY_MS;
    expect(mem.load()).toEqual(state);
    // Past EMPTY_MS the room starts over, but the token still makes this device its host.
    t += 1;
    expect(mem.load()).toEqual({ token: 'tok', approved: [], fails: 0, locked: false, rotations: [] });
    t += 24 * 60 * 60 * 1000;
    expect(mem.load()).toBeUndefined();
    expect(store.length).toBe(0);
    expect(
      storedHostMemory(
        'topic2',
        () => store,
        () => t,
      ).load(),
    ).toBeUndefined();
  });

  it('a damaged or blocked store remembers nothing and throws nothing', () => {
    const store = fakeStorage();
    store.setItem('bloop-room:x', '{not json');
    expect(storedHostMemory('x', () => store).load()).toBeUndefined();
    store.setItem('bloop-room:x', JSON.stringify({ token: 5, at: Date.now() }));
    expect(storedHostMemory('x', () => store).load()).toBeUndefined();
    const blocked = () => {
      throw new Error('blocked');
    };
    expect(storedHostMemory('x', blocked).load()).toBeUndefined();
    expect(() => storedHostMemory('x', blocked).save(state)).not.toThrow();
  });
});
