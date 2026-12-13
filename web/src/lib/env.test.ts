import { describe, expect, it } from 'vitest';
import { roomLink } from '../../../shared/src/code.ts';
import { DEFAULT_WEB_ORIGIN, publicWebOrigin } from './env.ts';

describe('the public web origin', () => {
  it('defaults to the pages.dev app', () => {
    expect(DEFAULT_WEB_ORIGIN).toBe('https://bloop-ed3.pages.dev');
    expect(publicWebOrigin(undefined)).toBe('https://bloop-ed3.pages.dev');
    expect(publicWebOrigin('')).toBe('https://bloop-ed3.pages.dev');
  });

  it('takes VITE_PUBLIC_WEB_ORIGIN, keeping only its origin', () => {
    expect(publicWebOrigin('https://bloop.example/')).toBe('https://bloop.example');
    expect(publicWebOrigin(' https://bloop.example/app?x=1 ')).toBe('https://bloop.example');
  });

  it('ignores anything that is not an http(s) URL', () => {
    expect(publicWebOrigin('bloop-ed3.pages.dev')).toBe(DEFAULT_WEB_ORIGIN);
    expect(publicWebOrigin('javascript:alert(1)')).toBe(DEFAULT_WEB_ORIGIN);
    expect(publicWebOrigin('file:///C:/bloop/index.html')).toBe(DEFAULT_WEB_ORIGIN);
  });

  it('makes room links whose secret stays in the fragment', () => {
    const link = roomLink(publicWebOrigin(undefined), {
      nameplate: '42',
      password: 'tiger-moon',
      secret: 'abc',
    });
    expect(link).toBe('https://bloop-ed3.pages.dev/r/42#tiger-moon.abc');
  });
});
