import { describe, expect, it } from 'vitest';
import { contentSecurityPolicy, securityHeaders } from './csp.ts';
import { PUBLIC_IROH_RELAYS, PUBLIC_NOSTR_RELAYS, signalList } from './publicSignal.ts';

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

  it('lets the desktop page talk to its own app', () => {
    const p = contentSecurityPolicy({ desktop: true });
    expect(directive(p, 'connect-src')).toBe("connect-src 'self' ipc: http://ipc.localhost");
    expect(p).not.toContain('frame-ancestors');
  });

  it('leaves out of a <meta> tag only what browsers ignore there', () => {
    const header = contentSecurityPolicy({ publicSignal: PUBLIC_NOSTR_RELAYS });
    const meta = contentSecurityPolicy({ publicSignal: PUBLIC_NOSTR_RELAYS, meta: true });
    expect(meta).not.toContain('frame-ancestors');
    expect(header).toBe(`${meta}; frame-ancestors 'none'`);
  });

  it('names exactly the Nostr and iroh relays the app reaches', () => {
    const p = contentSecurityPolicy({
      publicSignal: [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_IROH_RELAYS, 'wss://nos.lol/', 'wss://t.example:7073/path'],
    });
    const origins = [...PUBLIC_NOSTR_RELAYS, ...PUBLIC_IROH_RELAYS, 'wss://t.example:7073'];
    expect(directive(p, 'connect-src')).toBe(`connect-src 'self' ${origins.join(' ')}`);
    expect(p).not.toMatch(/https?:|\*/);
  });

  it('refuses a relay that is not a plain wss:// host, or could rewrite the policy', () => {
    for (const url of ['ws://relay.example', 'wss://a.dev;script-src', 'https://a.dev'])
      expect(() => contentSecurityPolicy({ publicSignal: [url] })).toThrow();
    expect(() => contentSecurityPolicy({ publicSignal: ['ws://127.0.0.1:7000'] })).not.toThrow();
  });

  it('is sent by a server as a header beside nosniff and no-referrer', () => {
    const h = securityHeaders([...PUBLIC_NOSTR_RELAYS, ...PUBLIC_IROH_RELAYS]);
    expect(h['Content-Security-Policy']).toMatch(/^default-src 'none'; .*frame-ancestors 'none'$/);
    expect(h['X-Content-Type-Options']).toBe('nosniff');
    expect(h['Referrer-Policy']).toBe('no-referrer');
  });
});

describe('the public signaling lists', () => {
  it('are used when nothing is configured, replaced by a list, and emptied by "none"', () => {
    expect(signalList(undefined, PUBLIC_NOSTR_RELAYS)).toEqual(PUBLIC_NOSTR_RELAYS);
    expect(signalList(' ', PUBLIC_NOSTR_RELAYS)).toEqual(PUBLIC_NOSTR_RELAYS);
    expect(signalList('wss://a.example, nonsense', PUBLIC_NOSTR_RELAYS)).toEqual(['wss://a.example']);
    expect(signalList('none', PUBLIC_IROH_RELAYS)).toEqual([]);
  });
});
