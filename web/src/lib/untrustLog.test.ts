import { describe, expect, it } from 'vitest';
import { untrustLog } from './untrustLog.ts';

function memory() {
  const m = new Map<string, string>();
  return {
    m,
    store: {
      getItem: (k: string) => m.get(k) ?? null,
      setItem: (k: string, v: string) => void m.set(k, v),
      removeItem: (k: string) => void m.delete(k),
      key: (i: number) => [...m.keys()][i] ?? null,
      get length() {
        return m.size;
      },
    },
  };
}

describe('the log of removed trust', () => {
  it('lists what was noted, by contact, and only its own entries', () => {
    const { m, store } = memory();
    m.set('bloop-pref:userName', '"Sam"');
    const log = untrustLog(() => store);
    const a = log.note('aa');
    log.note('bb');
    expect([...log.open()]).toEqual([
      ['aa', a],
      ['bb', expect.any(String)],
    ]);
  });

  it('keeps a newer removal’s note when an older write finishes', () => {
    const { store } = memory();
    const log = untrustLog(() => store);
    const first = log.note('aa');
    const second = log.note('aa');
    log.clear('aa', first);
    expect(log.open().get('aa')).toBe(second);
    log.clear('aa', second);
    expect(log.open().size).toBe(0);
  });

  it('is cleared outright when trust is given again', () => {
    const { store } = memory();
    const log = untrustLog(() => store);
    log.note('aa');
    log.clear('aa');
    expect(log.open().size).toBe(0);
  });

  it('does nothing, and throws nothing, where storage is missing or blocked', () => {
    const blocked = untrustLog(() => {
      throw new Error('SecurityError');
    });
    expect(() => blocked.note('aa')).not.toThrow();
    expect(blocked.open().size).toBe(0);
    expect(untrustLog(() => undefined).open().size).toBe(0);
  });
});
