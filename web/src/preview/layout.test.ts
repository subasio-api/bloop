import { describe, expect, it } from 'vitest';
import { folderParts } from '../lib/relPath.ts';
import { fitInCell, handoffFolder, planSheet, shortName, startHereNote } from './layout.ts';

describe('contact sheet layout', () => {
  it('puts up to four across and wraps, with no cell outside the sheet or on another', () => {
    const p = planSheet(6);
    expect(p.cols).toBe(4);
    expect(p.cells).toHaveLength(6);
    for (const c of p.cells) {
      expect(c.x + c.w).toBeLessThanOrEqual(p.width);
      expect(c.y + c.h + p.label).toBeLessThanOrEqual(p.height);
    }
    const spots = new Set(p.cells.map((c) => `${c.x},${c.y}`));
    expect(spots.size).toBe(6);
    expect(p.cells[4]!.y).toBeGreaterThan(p.cells[0]!.y);
    expect(p.cells[4]!.x).toBe(p.cells[0]!.x);
  });
  it('is narrower for fewer pictures and empty for none', () => {
    expect(planSheet(2).cols).toBe(2);
    expect(planSheet(1).cells).toHaveLength(1);
    expect(planSheet(0)).toMatchObject({ width: 0, height: 0, cells: [] });
  });
  it('fits a picture whole inside its cell, centred', () => {
    const cell = { x: 10, y: 20, w: 240, h: 240 };
    expect(fitInCell(cell, 4000, 2000)).toEqual({ x: 10, y: 80, w: 240, h: 120 });
    expect(fitInCell(cell, 100, 200)).toEqual({ x: 70, y: 20, w: 120, h: 240 });
    expect(fitInCell(cell, 0, 5).w).toBe(0);
  });
  it('shortens long names but keeps the ending', () => {
    expect(shortName('a.jpg')).toBe('a.jpg');
    const s = shortName('a-very-long-holiday-photo-name-from-the-beach-2024.jpg');
    expect(s.length).toBeLessThanOrEqual(28);
    expect(s.endsWith('2024.jpg')).toBe(true);
    expect(s).toContain('…');
  });
});

describe('handoff', () => {
  it('makes a folder name the receiver accepts', () => {
    for (const t of ['Q3 plan', '../../etc', 'a/b\\c', 'C:\\x', '...', '', '  ', 'x'.repeat(500), 'tab\there']) {
      const f = handoffFolder(t);
      expect(folderParts(f), JSON.stringify(t)).not.toBeNull();
      expect(f.length).toBeLessThanOrEqual(80);
    }
    expect(handoffFolder('Q3 plan')).toBe('Q3 plan');
  });
  it('writes the note with the message and every file', () => {
    const note = startHereNote('Q3 plan', 'Read the deck first.', [
      { name: 'deck.pdf', size: 1 },
      { name: 'numbers.xlsx', size: 2 },
    ]);
    expect(note).toContain('Q3 plan');
    expect(note).toContain('Read the deck first.');
    expect(note).toContain('- deck.pdf');
    expect(note).toContain('- numbers.xlsx');
    expect(note).toContain('In this folder (2)');
    expect(startHereNote('', '', [])).toContain('Handoff');
  });
});
