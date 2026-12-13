import { beforeEach, describe, expect, it, vi } from 'vitest';

const invoke = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

import { saveLocationApi } from './saveLocation.ts';

beforeEach(() => invoke.mockClear());

describe('saveLocationApi', () => {
  it('is nothing in a browser', () => {
    expect(saveLocationApi(false)).toBeNull();
  });
  it('asks Rust for each thing, passing only the path to reveal', async () => {
    const api = saveLocationApi(true)!;
    await api.get();
    await api.choose();
    await api.reset();
    await api.reveal('C:\\Users\\a\\Downloads\\x.pdf');
    await api.reveal();
    expect(invoke.mock.calls).toEqual([
      ['save_folder_get', undefined],
      ['save_folder_choose', undefined],
      ['save_folder_reset', undefined],
      ['reveal_saved', { path: 'C:\\Users\\a\\Downloads\\x.pdf' }],
      ['reveal_saved', { path: null }],
    ]);
  });
});
