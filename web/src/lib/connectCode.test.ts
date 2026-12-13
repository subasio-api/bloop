import { describe, expect, it } from 'vitest';
import { roomLink } from '@bloop/shared';
import { readConnectCode } from './connectCode.ts';

const SECRET = 'AbCdEfGhIjKlMnOpQrStUv';
const ROOM = { nameplate: '42', password: 'tiger-pixel', secret: SECRET };

describe('the smart connect box', () => {
  it('reads a typed room code (number in the middle)', () => {
    expect(readConnectCode('tiger-42-pixel')).toEqual({
      kind: 'room',
      code: { nameplate: '42', password: 'tiger-pixel' },
      from: 'code',
    });
    expect(readConnectCode('  Tiger 42 Pixel ')?.kind).toBe('room');
  });

  it('reads a pairing code (number first)', () => {
    expect(readConnectCode('7-acorn-amber')).toEqual({
      kind: 'pair-code',
      code: { nameplate: 7, words: ['acorn', 'amber'] },
    });
    expect(readConnectCode('007 Acorn, amber')?.kind).toBe('pair-code');
  });

  it('reads a pairing QR code and a device link code', () => {
    expect(readConnectCode('bloop1ABCDEFG')).toEqual({ kind: 'pair-qr', payload: 'bloop1ABCDEFG' });
    const key = 'a'.repeat(64);
    const nonce = 'b'.repeat(32);
    expect(readConnectCode(`bloop-link:${key}.${nonce}`)).toEqual({ kind: 'link-device', key, nonce });
  });

  it('reads invite links from the public web app, with the secret kept', () => {
    const link = roomLink('https://bloop-ed3.pages.dev', ROOM);
    expect(readConnectCode(link)).toEqual({ kind: 'room', code: ROOM, from: 'link' });
    expect(readConnectCode(link.replace('https://', ''))).toEqual({ kind: 'room', code: ROOM, from: 'link' });
    expect(readConnectCode('http://localhost:5173/r/42#tiger-pixel')).toEqual({
      kind: 'room',
      code: { nameplate: '42', password: 'tiger-pixel' },
      from: 'link',
    });
  });

  it('reads the link of a copy opened from disk', () => {
    expect(readConnectCode(`file:///C:/bloop/index.html#/r/42#tiger-pixel.${SECRET}`)).toEqual({
      kind: 'room',
      code: ROOM,
      from: 'link',
    });
  });

  it('refuses broken links instead of guessing a code from them', () => {
    expect(readConnectCode('https://bloop-ed3.pages.dev/r/42')).toBeUndefined();
    expect(readConnectCode('https://bloop-ed3.pages.dev/r/42#tiger-pixel.short')).toBeUndefined();
    expect(readConnectCode('https://evil.example/tiger-42-pixel')).toBeUndefined();
  });

  it('refuses everything else', () => {
    for (const text of ['', '   ', 'hello', 'tiger-42', 'zzz-42-tiger', '0-acorn-amber', '1000-acorn-amber', 'bloop-link:xyz'])
      expect(readConnectCode(text), text).toBeUndefined();
  });
});
