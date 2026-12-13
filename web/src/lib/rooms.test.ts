import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fakeIdb } from './fakeIdb.test-helper.ts';
import { MAX_NAME, cleanName, codeOf, ordered, overflow, visited, type SavedRoom } from './roomRules.ts';

const room = (roomId: string, usedAt: number, pinnedAt?: number): SavedRoom => ({
  roomId,
  password: 'apple-river',
  roomSecret: 's'.repeat(22),
  name: '',
  usedAt,
  ...(pinnedAt !== undefined ? { pinnedAt } : {}),
});

describe('saved rooms: the rules (H2)', () => {
  it('list pinned rooms first (newest pin first), then the most recently used', () => {
    const list = [room('1', 10), room('2', 30), room('3', 5, 100), room('4', 1, 200)];
    expect(ordered(list).map((r) => r.roomId)).toEqual(['4', '3', '2', '1']);
  });

  it('keep a room only with its secret, and keep its name and pin when it is visited again', () => {
    expect(visited(undefined, { nameplate: '7', password: 'a-b' }, 1)).toBeUndefined();
    const first = visited(undefined, { nameplate: '7', password: 'a-b', secret: 'x' }, 1)!;
    expect(first).toEqual({ roomId: '7', password: 'a-b', roomSecret: 'x', name: '', usedAt: 1 });
    expect(codeOf(first)).toEqual({ nameplate: '7', password: 'a-b', secret: 'x' });
    const named = { ...first, name: 'Kitchen', pinnedAt: 3 };
    // The host changed the words after wrong guesses: the new ones are kept with the old name.
    expect(visited(named, { nameplate: '7', password: 'c-d', secret: 'x' }, 9)).toEqual({
      ...named,
      password: 'c-d',
      usedAt: 9,
    });
  });

  it('forget the least recently used unpinned rooms past the limit, never a pinned one', () => {
    const list = [room('a', 1), room('b', 5), room('c', 3), room('p', 0, 1), room('q', 0, 2)];
    expect(overflow(list, 4)).toEqual(['a']);
    expect(overflow(list, 3)).toEqual(['c', 'a']);
    expect(overflow(list, 1)).toEqual(['b', 'c', 'a']);
    expect(overflow(list, 10)).toEqual([]);
  });

  it('clean names to one short line', () => {
    expect(cleanName('  Team\n  room  ')).toBe('Team room');
    expect(cleanName('x'.repeat(100))).toHaveLength(MAX_NAME);
  });
});

describe('saved rooms: on this device (H2)', () => {
  let stored: Map<string, unknown>;
  beforeEach(() => {
    stored = new Map();
    vi.resetModules();
    vi.doMock('idb-keyval', () => fakeIdb(stored));
  });

  it('are remembered, renamed, pinned, switched between and forgotten', async () => {
    const rooms = await import('./rooms.ts');
    const seen = vi.fn();
    rooms.onRoomsChange(seen);
    await rooms.rememberRoom({ nameplate: '12', password: 'a-b', secret: 'k1' }, 1);
    await rooms.rememberRoom({ nameplate: '34', password: 'c-d', secret: 'k2' }, 2);
    await rooms.rememberRoom({ nameplate: '56', password: 'e-f' }, 3); // no secret: not kept
    expect((await rooms.listRooms()).map((r) => r.roomId)).toEqual(['34', '12']);

    await rooms.renameRoom('12', '  Family  ');
    await rooms.pinRoom('12', true, 50);
    let list = await rooms.listRooms();
    expect(list.map((r) => [r.roomId, r.name, r.pinnedAt])).toEqual([
      ['12', 'Family', 50],
      ['34', '', undefined],
    ]);
    // Going back to a room keeps what the person set.
    await rooms.rememberRoom(rooms.codeOf(list[1]), 60);
    expect((await rooms.listRooms()).map((r) => r.roomId)).toEqual(['12', '34']);

    await rooms.pinRoom('12', false);
    list = await rooms.listRooms();
    expect(list.map((r) => r.roomId)).toEqual(['34', '12']);
    expect('pinnedAt' in list[1]).toBe(false);

    await rooms.forgetRoom('34');
    expect((await rooms.listRooms()).map((r) => r.roomId)).toEqual(['12']);
    await rooms.renameRoom('gone', 'x'); // a forgotten room is not made again
    expect(stored.has('gone')).toBe(false);
    expect(seen).toHaveBeenCalledTimes(7);
  });

  it('keep at most MAX_ROOMS', async () => {
    const rooms = await import('./rooms.ts');
    await rooms.rememberRoom({ nameplate: 'pinned', password: 'a-b', secret: 'k' }, 0);
    await rooms.pinRoom('pinned', true, 1);
    for (let i = 0; i < rooms.MAX_ROOMS + 5; i++)
      await rooms.rememberRoom({ nameplate: `r${i}`, password: 'a-b', secret: 'k' }, i + 1);
    const ids = (await rooms.listRooms()).map((r) => r.roomId);
    expect(ids).toHaveLength(rooms.MAX_ROOMS);
    expect(ids[0]).toBe('pinned');
    expect(ids).not.toContain('r0');
  });
});
