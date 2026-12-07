// The strict Content-Security-Policy of the built app, and the signal server rules it depends on.
// vite.config.ts uses it: the web build writes it to `_headers` (Cloudflare Pages), the desktop build
// puts it in a <meta> tag. Both name the one signal host the app was built with. The dev server has none.

const isLocalHost = (host: string) => /^(localhost|127\.0\.0\.1)(:\d+)?$/.test(host);

/**
 * Whether to reach the signal server over https/wss. A deployed server is always reached securely:
 * the desktop app's own page can be plain http (http://tauri.localhost), which says nothing about it.
 */
export const signalTls = (configured: string | undefined, pageProtocol: string) =>
  (!!configured && !isLocalHost(configured)) || pageProtocol === 'https:';

export function contentSecurityPolicy({
  signalHost,
  desktop = false,
}: {
  signalHost?: string;
  desktop?: boolean;
}) {
  if (signalHost && !/^[a-z0-9.-]+(:\d+)?$/i.test(signalHost)) {
    throw new Error(
      `VITE_SIGNAL_HOST must be a bare host like bloop-signal.you.workers.dev (no https://, no path), got "${signalHost}"`,
    );
  }
  const signal = !signalHost
    ? []
    : isLocalHost(signalHost)
      ? [`http://${signalHost}`, `ws://${signalHost}`]
      : [`https://${signalHost}`, `wss://${signalHost}`];
  const rules: Record<string, string[]> = {
    'default-src': ["'none'"],
    // 'wasm-unsafe-eval' lets the key exchange and file hashing run. It does not allow eval().
    'script-src': ["'self'", "'wasm-unsafe-eval'"],
    // The QR scanner and the confetti start their workers from blob: URLs.
    'worker-src': ["'self'", 'blob:'],
    // The dialog and animation libraries add <style> tags while running.
    'style-src': ["'self'", "'unsafe-inline'"],
    'img-src': ["'self'", 'data:', 'blob:'],
    'font-src': ["'self'"],
    'media-src': ["'self'", 'blob:'],
    // `ipc:` and ipc.localhost are how the desktop app's page talks to the app itself.
    'connect-src': ["'self'", ...signal, ...(desktop ? ['ipc:', 'http://ipc.localhost'] : [])],
    'manifest-src': ["'self'"],
    'base-uri': ["'none'"],
    'form-action': ["'none'"],
    // Browsers ignore this one in a <meta> tag, and nothing can frame the desktop app.
    ...(desktop ? {} : { 'frame-ancestors': ["'none'"] }),
  };
  return Object.entries(rules)
    .map(([name, values]) => `${name} ${values.join(' ')}`)
    .join('; ');
}

/** The response headers of the deployed web app. */
export const securityHeaders = (signalHost?: string): Record<string, string> => ({
  'Content-Security-Policy': contentSecurityPolicy({ signalHost }),
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'no-referrer',
});

/** Cloudflare Pages `_headers` format: apply them to every path. */
export const headersFile = (headers: Record<string, string>) =>
  ['/*', ...Object.entries(headers).map(([k, v]) => `  ${k}: ${v}`), ''].join('\n');
