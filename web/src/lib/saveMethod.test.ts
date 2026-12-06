import { describe, expect, it } from 'vitest';
import { chooseSaveMethod } from './saveMethod.ts';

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
