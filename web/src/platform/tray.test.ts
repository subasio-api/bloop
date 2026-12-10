import { describe, expect, it } from 'vitest';
import type { InboxItem } from '../store.ts';
import { receivingPercent } from './tray.ts';

const file = (
  received: number,
  size: number,
  status: 'offered' | 'receiving' | 'done' | 'bad',
  paused = false,
): InboxItem => ({
  id: `${received}-${size}-${status}`,
  from: 'a',
  at: 0,
  file: { name: 'f', size, mime: '', store: '', received, status, paused },
});

describe('receivingPercent', () => {
  it('is null when nothing is coming in', () => {
    expect(receivingPercent([])).toBeNull();
    expect(receivingPercent([file(10, 10, 'done'), file(0, 10, 'offered')])).toBeNull();
  });

  it('adds up every file coming in, by bytes', () => {
    expect(receivingPercent([file(50, 100, 'receiving'), file(0, 100, 'receiving')])).toBe(25);
    expect(receivingPercent([file(50, 100, 'receiving'), file(10, 10, 'done')])).toBe(50);
  });

  it('ignores a paused file and never passes 100', () => {
    expect(receivingPercent([file(5, 100, 'receiving', true)])).toBeNull();
    expect(receivingPercent([file(500, 100, 'receiving')])).toBe(100);
  });

  it('shows 0 for an empty file in progress', () => {
    expect(receivingPercent([file(0, 0, 'receiving')])).toBe(0);
  });
});
