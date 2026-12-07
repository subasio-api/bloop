import { describe, expect, it } from 'vitest';
import { noteLine, systemNote, TITLE, wants, type NoteEvent } from './notify.ts';

const EVENTS: NoteEvent[] = ['file', 'text', 'request', 'chat', 'mention'];

describe('notification levels', () => {
  it('All notifies for everything, None for nothing', () => {
    expect(EVENTS.filter((e) => wants(e, 'all'))).toEqual(EVENTS);
    expect(EVENTS.filter((e) => wants(e, 'none'))).toEqual([]);
  });

  it('Limited skips chat that does not name you', () => {
    expect(EVENTS.filter((e) => wants(e, 'limited'))).toEqual([
      'file',
      'text',
      'request',
      'mention',
    ]);
  });
});

describe('notification words', () => {
  it('Discreet shows only "You have a bloop!"', () => {
    expect(systemNote('file', 'Sam', 'taxes.pdf', true)).toEqual({ title: TITLE });
  });

  it('otherwise says who, what and the detail', () => {
    expect(systemNote('file', 'Sam', 'taxes.pdf', false)).toEqual({
      title: TITLE,
      body: 'Sam sent you a file: taxes.pdf',
    });
    expect(systemNote('text', 'Sam', undefined, false).body).toBe(noteLine('text', 'Sam'));
  });

  it('cuts a very long message short', () => {
    expect(systemNote('chat', 'Sam', 'x'.repeat(500), false).body!.length).toBeLessThan(150);
  });
});
