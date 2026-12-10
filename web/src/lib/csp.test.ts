import { describe, expect, it } from 'vitest';
import { contentSecurityPolicy, headersFile, securityHeaders, signalTls } from './csp.ts';
import { PUBLIC_NOSTR_RELAYS, PUBLIC_TRACKERS, signalList } from './publicSignal.ts';

const directive = (policy: string, name: string) =>
  policy.split('; ').find((d) => d.startsWith(`${name} `));

describe('the Content-Security-Policy', () => {
  it('allows no third-party host, no eval and no inline script', () => {
    const p = contentSecurityPolicy({});
    expect(directive(p, 'default-src')).toBe("default-src 'none'");
    expect(directive(p, 'script-src')).toBe("script-src 'self' 'wasm-unsafe-eval'");
    expect(directive(p, 'connect-src')).toBe("connect-src 'self'");
    expect(directive(p, 'frame-ancestors')).toBe("frame-ancestors 'none'");
    expect(p).not.toMatch(/https?:|\*/);
  });

  it('names only the signal host the app was built with, securely', () => {
    const p = contentSecurityPolicy({ signalHost: 'bloop-signal.me.workers.dev' });
    expect(directive(p, 'connect-src')).toBe(
      "connect-src 'self' https://bloop-signal.me.workers.dev wss://bloop-signal.me.workers.dev",
    );
  });

  it('lets the desktop page talk to its own app', () => {
    const p = contentSecurityPolicy({ signalHost: 'localhost:8787', desktop: true });
    expect(directive(p, 'connect-src')).toBe(
      "connect-src 'self' http://localhost:8787 ws://localhost:8787 ipc: http://ipc.localhost",
    );
    expect(p).not.toContain('frame-ancestors');
  });

  it('refuses a signal host that could rewrite the policy or has a scheme', () => {
    for (const signalHost of ['https://a.dev', 'a.dev; script-src *', 'a.dev b.dev', 'a.dev/x'])
      expect(() => contentSecurityPolicy({ signalHost })).toThrow('VITE_SIGNAL_HOST');
  });

  it('names exactly the Nostr relays and trackers the app signals through', () => {
    const p = contentSecurityPolicy({
      publicSignal: [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_TRACKERS, 'wss://nos.lol/', 'wss://t.example:7073/announce'],
    });
    const origins = [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_TRACKERS, 'wss://t.example:7073'];
    expect(directive(p, 'connect-src')).toBe(`connect-src 'self' ${origins.join(' ')}`);
    expect(p).not.toMatch(/https?:|\*/);
  });

  it('refuses a relay that is not a plain wss:// host, or could rewrite the policy', () => {
    for (const url of ['ws://relay.example', 'wss://a.dev;script-src', 'https://a.dev'])
      expect(() => contentSecurityPolicy({ publicSignal: [url] })).toThrow();
    expect(() => contentSecurityPolicy({ publicSignal: ['ws://127.0.0.1:7000'] })).not.toThrow();
  });

  it('is written for Cloudflare Pages within its 2,000-character line limit', () => {
    const file = headersFile(
      securityHeaders('bloop-signal.me.workers.dev', [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_TRACKERS]),
    );
    expect(file.startsWith('/*\n  Content-Security-Policy: default-src')).toBe(true);
    for (const line of file.split('\n')) expect(line.length).toBeLessThan(2000);
  });
});

describe('the public signaling lists', () => {
  it('are used when nothing is configured, replaced by a list, and emptied by "none"', () => {
    expect(signalList(undefined, PUBLIC_NOSTR_RELAYS)).toEqual(PUBLIC_NOSTR_RELAYS);
    expect(signalList(' ', PUBLIC_NOSTR_RELAYS)).toEqual(PUBLIC_NOSTR_RELAYS);
    expect(signalList('wss://a.example, nonsense', PUBLIC_NOSTR_RELAYS)).toEqual(['wss://a.example']);
    expect(signalList('none', PUBLIC_TRACKERS)).toEqual([]);
  });
});

describe('reaching the signal server', () => {
  it('is secure for a deployed server, whatever the page itself is served over', () => {
    expect(signalTls('bloop-signal.me.workers.dev', 'http:')).toBe(true);
    expect(signalTls('bloop-signal.me.workers.dev', 'tauri:')).toBe(true);
  });

  it('follows the page in development', () => {
    expect(signalTls(undefined, 'http:')).toBe(false);
    expect(signalTls(undefined, 'https:')).toBe(true);
    expect(signalTls('localhost:8787', 'http:')).toBe(false);
  });
});
