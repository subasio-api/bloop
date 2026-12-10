import { afterEach, describe, expect, it, vi } from 'vitest';
import { networkTest } from './connectionTest.ts';

afterEach(() => vi.unstubAllGlobals());

describe('networkTest', () => {
  it('is not offered in a browser', () => {
    expect(networkTest()).toBeNull();
  });

  it('asks the app in the desktop shell', async () => {
    const invoke = vi.fn().mockResolvedValue('Network\nUDP out over IPv4: yes');
    vi.doMock('@tauri-apps/api/core', () => ({ invoke }));
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    const test = networkTest();
    expect(test).not.toBeNull();
    expect(await test!()).toBe('Network\nUDP out over IPv4: yes');
    expect(invoke).toHaveBeenCalledWith('connection_test');
  });
});
