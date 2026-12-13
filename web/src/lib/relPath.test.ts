import { describe, expect, it } from 'vitest';
import { MAX_FOLDER_DEPTH, folderOfPath, folderParts, numbered, topFolder } from './relPath.ts';

describe('folderParts', () => {
  it('splits a plain relative path', () => {
    expect(folderParts('Photos')).toEqual(['Photos']);
    expect(folderParts('Photos/2024/Été à Nice [1] %20+')).toEqual(['Photos', '2024', 'Été à Nice [1] %20+']);
  });

  it.each([
    ['..'],
    ['../etc'],
    ['Photos/../../secret'],
    ['Photos/..'],
    ['./Photos'],
    ['Photos/./x'],
    ['/etc/passwd'],
    ['//server/share'],
    ['\\\\server\\share'],
    ['C:/Windows'],
    ['c:Windows'],
    ['Photos\\..\\..\\x'],
    ['Photos\\x'],
    ['Photos//x'],
    ['Photos/'],
    [''],
    ['Pho\u0000tos'],
    ['Pho\ntos'],
  ])('refuses %j', (path) => {
    expect(folderParts(path)).toBeNull();
  });

  it('refuses what is not a string', () => {
    expect(folderParts(undefined)).toBeNull();
    expect(folderParts(42)).toBeNull();
    expect(folderParts(['a'])).toBeNull();
  });

  it('refuses paths too deep or names too long', () => {
    expect(folderParts(Array(MAX_FOLDER_DEPTH).fill('a').join('/'))).toHaveLength(MAX_FOLDER_DEPTH);
    expect(folderParts(Array(MAX_FOLDER_DEPTH + 1).fill('a').join('/'))).toBeNull();
    expect(folderParts('a'.repeat(256))).toBeNull();
  });
});

describe('folderOfPath', () => {
  it('gives the folder of a picked file', () => {
    expect(folderOfPath('Photos/2024/cat.jpg')).toBe('Photos/2024');
    expect(folderOfPath('/Photos/cat.jpg')).toBe('Photos');
  });

  it('gives nothing for a loose file or an unsafe path', () => {
    expect(folderOfPath('cat.jpg')).toBeUndefined();
    expect(folderOfPath('')).toBeUndefined();
    expect(folderOfPath('../cat.jpg')).toBeUndefined();
  });

  it('names the top folder', () => {
    expect(topFolder('Photos/2024')).toBe('Photos');
  });
});

describe('numbered', () => {
  it('numbers files before the extension and folders at the end', () => {
    expect(numbered('photo.jpg', 0, true)).toBe('photo.jpg');
    expect(numbered('photo.jpg', 1, true)).toBe('photo (1).jpg');
    expect(numbered('.env', 2, true)).toBe('.env (2)');
    expect(numbered('My.Folder', 1, false)).toBe('My.Folder (1)');
  });
});
