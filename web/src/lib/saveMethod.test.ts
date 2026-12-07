import { describe, expect, it } from 'vitest';
import { chooseSaveMethod, trySave, type SaveMethod } from './saveMethod.ts';

const base = { tauri: false, picker: false, ios: false, canShare: false };

describe('chooseSaveMethod', () => {
  it('Chrome/Edge use the save picker, then a download', () => {
    expect(chooseSaveMethod({ ...base, picker: true })).toEqual(['picker', 'download']);
  });
  it('Brave/Firefox (no picker) fall back to a download', () => {
    expect(chooseSaveMethod(base)).toEqual(['download']);
  });
  it('Safari on iPhone uses the share sheet, then a download', () => {
    expect(chooseSaveMethod({ ...base, ios: true, canShare: true })).toEqual(['share', 'download']);
  });
  it('iOS without file sharing still downloads', () => {
    expect(chooseSaveMethod({ ...base, ios: true })).toEqual(['download']);
  });
  it('the desktop app tries its native save first', () => {
    expect(chooseSaveMethod({ ...base, tauri: true, picker: true })[0]).toBe('native');
  });
});

describe('trySave (iPhone: a share sheet that refuses must not lose the file)', () => {
  const ways = (share: () => Promise<void>, used: SaveMethod[]) => ({
    native: async () => {},
    picker: async () => {},
    share,
    download: async () => void used.push('download'),
  });
  const failing = (name: string) => async () => {
    throw new DOMException('no', name);
  };

  it('downloads when sharing fails, for example a file too big to share', async () => {
    const used: SaveMethod[] = [];
    const how = await trySave(['share', 'download'], ways(failing('NotAllowedError'), used));
    expect(how).toBe('download');
    expect(used).toEqual(['download']);
  });

  it('does nothing more when the person closes the sheet', async () => {
    const used: SaveMethod[] = [];
    const how = await trySave(['share', 'download'], ways(failing('AbortError'), used));
    expect(how).toBe('cancelled');
    expect(used).toEqual([]);
  });
});
