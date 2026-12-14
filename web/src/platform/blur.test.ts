import { describe, expect, it, vi } from 'vitest';
import { initBlur } from './blur.ts';

describe('initBlur', () => {
  it('sets data-blur when the window loses focus and clears it on focus', () => {
    vi.stubGlobal('document', { hasFocus: () => true });
    const root = { dataset: {} as Record<string, string> } as unknown as HTMLElement;
    const win = new EventTarget() as unknown as Window;
    const stop = initBlur(root, win);
    expect(root.dataset.blur).toBe('false');
    win.dispatchEvent(new Event('blur'));
    expect(root.dataset.blur).toBe('true');
    win.dispatchEvent(new Event('focus'));
    expect(root.dataset.blur).toBe('false');
    stop();
    win.dispatchEvent(new Event('blur'));
    expect(root.dataset.blur).toBe('false');
    vi.unstubAllGlobals();
  });
});
