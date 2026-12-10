import { describe, expect, it, vi } from 'vitest';
import type { Device } from '../lib/people.ts';
import { noteLine, systemNote } from '../lib/notify.ts';
import { ApprovalBatch, BATCH_MS } from './approval.ts';

/** A clock the test moves by hand. */
function clock() {
  let now = 0;
  let next = 1;
  const timers = new Map<number, { at: number; fn: () => void }>();
  return {
    wait: (fn: () => void, ms: number) => {
      timers.set(next, { at: now + ms, fn });
      return next++;
    },
    stop: (t: number) => void timers.delete(t),
    tick(ms: number) {
      now += ms;
      for (const [id, t] of [...timers]) {
        if (t.at <= now) {
          timers.delete(id);
          t.fn();
        }
      }
    },
  };
}

const dev = (key: string) => ({ key }) as Device;

describe('approval notes', () => {
  it('three files from one device are one note with the count', () => {
    const sent: [string, string, number][] = [];
    const c = clock();
    const b = new ApprovalBatch((d, name, n) => sent.push([d.key, name, n]), c.wait, c.stop);
    b.add(dev('a'), 'one.pdf');
    c.tick(100);
    b.add(dev('a'), 'two.pdf');
    b.add(dev('a'), 'three.pdf');
    c.tick(BATCH_MS - 1);
    expect(sent).toEqual([]);
    c.tick(1);
    expect(sent).toEqual([['a', 'one.pdf', 3]]);
  });

  it('two senders are two notes, and a later file is a new note', () => {
    const sent: [string, number][] = [];
    const c = clock();
    const b = new ApprovalBatch((d, _n, n) => sent.push([d.key, n]), c.wait, c.stop);
    b.add(dev('a'), 'x');
    b.add(dev('b'), 'y');
    c.tick(BATCH_MS);
    b.add(dev('a'), 'z');
    c.tick(BATCH_MS);
    expect(sent).toEqual([['a', 1], ['b', 1], ['a', 1]]);
  });

  it('words: "Alex wants to send you 3 files", the file name only for one, nothing in discreet mode', () => {
    expect(noteLine('approval', 'Alex', 3)).toBe('Alex wants to send you 3 files');
    expect(noteLine('approval', 'Alex')).toBe('Alex wants to send you a file');
    expect(systemNote('approval', 'Alex', 'a.pdf', false, 3).body).toBe('Alex wants to send you 3 files');
    expect(systemNote('approval', 'Alex', 'a.pdf', false, 1).body).toBe('Alex wants to send you a file: a.pdf');
    expect(systemNote('approval', 'Alex', 'a.pdf', true, 3).body).toBeUndefined();
  });
});

describe('while the window is hidden', () => {
  it('an approval notifies the system with the count; an auto-accepted file says it was sent', async () => {
    vi.resetModules();
    const shown: { title: string; body?: string }[] = [];
    vi.doMock('../platform/notifications.ts', () => ({
      showSystem: async (n: { title: string; body?: string }) => void shown.push(n),
      setBadge: () => {},
    }));
    vi.doMock('../lib/notify.ts', async (orig) => ({
      ...(await orig<typeof import('../lib/notify.ts')>()),
      isAway: () => true,
      addUnread: () => {},
    }));
    const { useBloop } = await import('../store.ts');
    useBloop.setState({ notifyLevel: 'limited', discreet: false });
    const { alertMe } = await import('./alert.ts');
    const device = { key: 'k', name: 'Alex', kind: 'laptop' } as unknown as Device;
    alertMe('approval', device, 'a.pdf', 3);
    alertMe('file', device, 'b.pdf');
    await Promise.resolve();
    expect(shown.map((n) => n.body)).toEqual([
      expect.stringMatching(/wants to send you 3 files$/),
      expect.stringMatching(/sent you a file: b\.pdf$/),
    ]);
    vi.doUnmock('../platform/notifications.ts');
    vi.doUnmock('../lib/notify.ts');
  });
});
