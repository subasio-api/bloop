import { afterEach, describe, expect, it, vi } from 'vitest';
import { pageLocation, pageOrigin, pageUrl } from './page.ts';

afterEach(() => vi.unstubAllGlobals());

const at = (protocol: string, pathname: string, hash: string, origin = 'https://bloop.test') =>
  vi.stubGlobal('location', { protocol, pathname, hash, origin });

describe('a page served over the web', () => {
  it('reads its route from the path', () => {
    at('https:', '/r/1234', '#tiger-moon');
    expect(pageLocation()).toEqual({ pathname: '/r/1234', hash: '#tiger-moon' });
    expect(pageUrl('/r/1234#tiger-moon')).toBe('/r/1234#tiger-moon');
    expect(pageOrigin()).toBe('https://bloop.test');
  });
});

describe('a page opened from disk', () => {
  const disk = (hash: string) => at('file:', '/C:/bloop/index.html', hash, 'null');

  it('keeps the route and the secret in the hash', () => {
    disk('#/r/1234#tiger-moon');
    expect(pageLocation()).toEqual({ pathname: '/r/1234', hash: '#tiger-moon' });
  });

  it('is at home with no hash, and reads routes without a secret', () => {
    disk('');
    expect(pageLocation()).toEqual({ pathname: '/', hash: '' });
    disk('#/join');
    expect(pageLocation()).toEqual({ pathname: '/join', hash: '' });
  });

  it('moves by changing only the hash, and its links go to the public web app', () => {
    disk('');
    expect(pageUrl('/r/1234#tiger-moon')).toBe('#/r/1234#tiger-moon');
    expect(pageOrigin()).toBe('https://bloop-ed3.pages.dev');
    expect(new URL(`${pageOrigin()}/r/1234#tiger-moon`).pathname).toBe('/r/1234');
  });
});

describe('the desktop app', () => {
  it('links and QR codes go to the public web app, not the app’s own origin', () => {
    at('http:', '/r/1234', '#tiger-moon', 'http://tauri.localhost');
    vi.stubGlobal('window', { __TAURI_INTERNALS__: {} });
    expect(pageOrigin()).toBe('https://bloop-ed3.pages.dev');
    expect(pageLocation()).toEqual({ pathname: '/r/1234', hash: '#tiger-moon' });
  });
});
