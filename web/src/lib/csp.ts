// The strict Content-Security-Policy of the built app. vite.config.ts puts it in a <meta> tag of every
// build (web, desktop and the single file), so it holds wherever the files are served from; `vite
// preview` also sends it as a header, with the few rules a <meta> tag can't carry. It names exactly the
// Nostr and iroh relays the app reaches. The dev server has none.
import { wsOrigin } from './publicSignal.ts';

/** The Nostr relays a build signals through, and its iroh relays (`publicSignal.ts`), by origin. */
export function signalOrigins(urls: string[]): string[] {
  const origins = [...new Set(urls.map(wsOrigin))];
  for (const o of origins)
    if (
      !/^wss:\/\/[a-z0-9.-]+(:\d+)?$/.test(o) &&
      !/^ws:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(o)
    )
      throw new Error(`Nostr and iroh relays must be wss:// hosts, got "${o}"`);
  return origins;
}

export function contentSecurityPolicy({
  desktop = false,
  publicSignal = [],
  inlineScripts,
  meta = false,
}: {
  desktop?: boolean;
  /** Nostr and iroh relays (URLs); the policy names exactly their hosts. */
  publicSignal?: string[];
  /** The single-file build: the hashes ('sha256-…') of its inline scripts. It has no files to load. */
  inlineScripts?: string[];
  /** For a <meta> tag, which can't carry `frame-ancestors` (browsers ignore it there). */
  meta?: boolean;
}) {
  const relays = signalOrigins(publicSignal);
  const rules: Record<string, string[]> = {
    'default-src': ["'none'"],
    // 'wasm-unsafe-eval' lets the key exchange and file hashing run. It does not allow eval().
    'script-src': [...(inlineScripts ?? ["'self'"]), "'wasm-unsafe-eval'"],
    // The QR scanner and the confetti start their workers from blob: URLs.
    'worker-src': ["'self'", 'blob:'],
    // The dialog and animation libraries add <style> tags while running.
    'style-src': ["'self'", "'unsafe-inline'"],
    'img-src': ["'self'", 'data:', 'blob:'],
    'font-src': [inlineScripts ? 'data:' : "'self'"],
    'media-src': ["'self'", 'blob:'],
    // `ipc:` and ipc.localhost are how the desktop app's page talks to the app itself.
    // The single file reads its own wasm from a data: URL.
    'connect-src': [
      inlineScripts ? 'data:' : "'self'",
      ...relays,
      ...(desktop ? ['ipc:', 'http://ipc.localhost'] : []),
    ],
    'manifest-src': ["'self'"],
    'base-uri': ["'none'"],
    'form-action': ["'none'"],
    // Browsers ignore this one in a <meta> tag, and nothing can frame the desktop app.
    ...(meta || desktop || inlineScripts ? {} : { 'frame-ancestors': ["'none'"] }),
  };
  return Object.entries(rules)
    .map(([name, values]) => `${name} ${values.join(' ')}`)
    .join('; ');
}

/** The response headers a server of the web app should send (`vite preview` does). */
export const securityHeaders = (publicSignal: string[] = []): Record<string, string> => ({
  'Content-Security-Policy': contentSecurityPolicy({ publicSignal }),
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
});
