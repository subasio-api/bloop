import { describe, expect, it } from 'vitest';
import { autostartApi } from './autostart.ts';

describe('autostartApi', () => {
  it('is absent in a browser, so nothing about it is shown', () => {
    expect(autostartApi(false)).toBeNull();
  });

  it('is there in the desktop app', () => {
    const api = autostartApi(true);
    expect(api).not.toBeNull();
    expect(typeof api?.set).toBe('function');
  });
});
