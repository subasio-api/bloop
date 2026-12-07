import { describe, expect, it, vi } from 'vitest';
import { installWay } from './install.ts';

// env.ts reads the page address as soon as it is imported.
vi.hoisted(() => vi.stubGlobal('location', { host: 'localhost', protocol: 'http:' }));

describe('the Install bloop button', () => {
  it('shows only when there is a way to install and bloop is not installed yet', () => {
    const base = { installed: false, ios: false, canPrompt: false };
    expect(installWay(base)).toBeUndefined();
    expect(installWay({ ...base, canPrompt: true })).toBe('prompt');
    expect(installWay({ ...base, ios: true })).toBe('guide');
    expect(installWay({ installed: true, ios: true, canPrompt: true })).toBeUndefined();
  });
});
