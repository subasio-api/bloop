import { describe, expect, it } from 'vitest';
import { isChunkLoadError } from './chunkLoad.ts';

describe('isChunkLoadError', () => {
  it('matches each browser’s wording for a module that failed to load', () => {
    for (const message of [
      'Failed to fetch dynamically imported module: http://localhost:5173/src/ui/decor/Furniture.tsx', // Chromium
      'error loading dynamically imported module: https://bloop.example/assets/Furniture-a1b2.js', // Firefox
      'Importing a module script failed.', // Safari
    ])
      expect(isChunkLoadError(new TypeError(message))).toBe(true);
  });

  it('leaves real bugs alone', () => {
    expect(isChunkLoadError(new TypeError("Cannot read properties of undefined (reading 'k')"))).toBe(
      false,
    );
    expect(isChunkLoadError(new Error('Failed to fetch'))).toBe(false);
    expect(isChunkLoadError('Failed to fetch dynamically imported module')).toBe(false);
    expect(isChunkLoadError(undefined)).toBe(false);
  });
});
