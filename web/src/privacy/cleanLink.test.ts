import { describe, expect, it } from 'vitest';
import { cleanLink, cleanLinksIn } from './cleanLink.ts';

describe('cleanLink', () => {
  it('takes out utm_*, fbclid and gclid and keeps the rest byte for byte', () => {
    const c = cleanLink('https://shop.example/p/1?color=red%20blue&utm_source=x&fbclid=abc&size=9&gclid=1#top')!;
    expect(c.url).toBe('https://shop.example/p/1?color=red%20blue&size=9#top');
    expect(c.removed).toEqual(['utm_source', 'fbclid', 'gclid']);
    expect(c.domain).toBe('shop.example');
  });
  it('drops the ? when nothing is left', () => {
    expect(cleanLink('https://a.example/x?utm_medium=m&utm_campaign=c')!.url).toBe('https://a.example/x');
  });
  it('leaves unknown parameters and look-alikes alone', () => {
    const link = 'https://a.example/x?utmx=1&ref=friend&q=utm_source&campaign=2';
    const c = cleanLink(link)!;
    expect(c.url).toBe(link);
    expect(c.removed).toEqual([]);
  });
  it('leaves a signed link completely alone', () => {
    const link = 'https://bucket.example/f.pdf?X-Amz-Signature=ab12&utm_source=x&X-Amz-Expires=60';
    const c = cleanLink(link)!;
    expect(c.url).toBe(link);
    expect(c.signed).toBe(true);
    expect(cleanLink('https://a.example/x?sig=1&fbclid=2')!.url).toBe('https://a.example/x?sig=1&fbclid=2');
  });
  it('matches names case-insensitively and encoded', () => {
    expect(cleanLink('https://a.example/?UTM_Source=1&FBCLID=2&k=v')!.url).toBe('https://a.example/?k=v');
    expect(cleanLink('https://a.example/?%75tm_source=1&k=v')!.url).toBe('https://a.example/?k=v');
  });
  it('returns nothing for text that is not a web link', () => {
    expect(cleanLink('hello')).toBeUndefined();
    expect(cleanLink('ftp://a.example/?utm_source=1')).toBeUndefined();
    expect(cleanLink('javascript:alert(1)')).toBeUndefined();
  });
  it('leaves a link with no query as it is', () => {
    expect(cleanLink('https://a.example/path#frag')!.url).toBe('https://a.example/path#frag');
  });
});

describe('cleanLinksIn', () => {
  it('cleans each link in a sentence and keeps the punctuation', () => {
    const r = cleanLinksIn('See https://a.example/x?utm_source=1&id=5, and (https://b.example/?fbclid=z).');
    expect(r.text).toBe('See https://a.example/x?id=5, and (https://b.example/).');
    expect(r.links.map((l) => l.domain)).toEqual(['a.example', 'b.example']);
  });
  it('leaves text without links untouched', () => {
    expect(cleanLinksIn('no links here').text).toBe('no links here');
  });
});
