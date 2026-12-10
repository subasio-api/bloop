import { describe, expect, it } from 'vitest';
import { PUBLIC_STUN } from './publicStun.ts';

describe('public STUN list', () => {
  const urls = PUBLIC_STUN.flatMap((s) => [s.urls].flat());

  it('has several servers, all plain stun: with no login', () => {
    expect(urls.length).toBeGreaterThanOrEqual(3);
    for (const u of urls) expect(u).toMatch(/^stun:[a-z0-9.-]+:\d+$/);
    for (const s of PUBLIC_STUN) {
      expect(s.username).toBeUndefined();
      expect(s.credential).toBeUndefined();
    }
  });

  it('names more than one operator, so one outage never stops direct connections', () => {
    const hosts = new Set(urls.map((u) => u.split(':')[1].split('.').slice(-2).join('.')));
    expect(hosts.size).toBeGreaterThanOrEqual(3);
  });
});
