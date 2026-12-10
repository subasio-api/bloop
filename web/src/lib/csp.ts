// The strict Content-Security-Policy of the built app, and the signal server rules it depends on.
// vite.config.ts uses it: the web build writes it to `_headers` (Cloudflare Pages), the desktop build
// puts it in a <meta> tag. Both name the one signal host the app was built with, and the Nostr relays
// and trackers it signals through. The dev server has none.
import { wsOrigin } from './publicSignal.ts';

const isLocalHost = (host: string) => /^(localhost|127\.0\.0\.1)(:\d+)?$/.test(host);

/**
 * Whether to reach the signal server over https/wss. A deployed server is always reached securely:
 * the desktop app's own page can be plain http (http://tauri.localhost), which says nothing about it.
 */
export const signalTls = (configured: string | undefined, pageProtocol: string) =>
  (!!configured && !isLocalHost(configured)) || pageProtocol === 'https:';

/** The Nostr relays and trackers a build signals through, and its iroh relays (`publicSignal.ts`), by origin. */
export function signalOrigins(urls: string[]): string[] {
  const origins = [...new Set(urls.map(wsOrigin))];
  for (const o of origins)
    if (
      !/^wss:\/\/[a-z0-9.-]+(:\d+)?$/.test(o) &&
      !/^ws:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(o)
    )
      throw new Error(`Nostr relays and trackers must be wss:// hosts, got "${o}"`);
  return origins;
}

export function contentSecurityPolicy({
  signalHost,
  desktop = false,
  publicSignal = [],
  inlineScripts,
}: {
  signalHost?: string;
  desktop?: boolean;
  /** Nostr relays and trackers (URLs); the policy names exactly their hosts. */
  publicSignal?: string[];
  /** The single-file build: the hashes ('sha256-…') of its inline scripts. It has no files to load. */
  inlineScripts?: string[];
}) {
  if (signalHost && !/^[a-z0-9.-]+(:\d+)?$/i.test(signalHost)) {
    throw new Error(
      `VITE_SIGNAL_HOST must be a bare host like bloop-signal.you.workers.dev (no https://, no path), got "${signalHost}"`,
    );
  }
  const relays = signalOrigins(publicSignal);
  const signal = !signalHost
    ? []
    : isLocalHost(signalHost)
      ? [`http://${signalHost}`, `ws://${signalHost}`]
      : [`https://${signalHost}`, `wss://${signalHost}`];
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
      ...signal,
      ...relays,
      ...(desktop ? ['ipc:', 'http://ipc.localhost'] : []),
    ],
    'manifest-src': ["'self'"],
    'base-uri': ["'none'"],
    'form-action': ["'none'"],
    // Browsers ignore this one in a <meta> tag, and nothing can frame the desktop app.
    ...(desktop || inlineScripts ? {} : { 'frame-ancestors': ["'none'"] }),
  };
  return Object.entries(rules)
    .map(([name, values]) => `${name} ${values.join(' ')}`)
    .join('; ');
}

/** The response headers of the deployed web app. */
export const securityHeaders = (
  signalHost?: string,
  publicSignal: string[] = [],
): Record<string, string> => ({
  'Content-Security-Policy': contentSecurityPolicy({ signalHost, publicSignal }),
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
});

/** Cloudflare Pages `_headers` format: apply them to every path. */
export const headersFile = (headers: Record<string, string>) =>
  ['/*', ...Object.entries(headers).map(([k, v]) => `  ${k}: ${v}`), ''].join('\n');
