import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { defineConfig, loadEnv, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import tailwind from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';
import basicSsl from '@vitejs/plugin-basic-ssl';
import { inlineWorkers, singleFile } from './vite/single.ts';
import { contentSecurityPolicy, securityHeaders } from './src/lib/csp.ts';
import { PUBLIC_IROH_RELAYS, PUBLIC_NOSTR_RELAYS, signalList } from './src/lib/publicSignal.ts';

// The local Nostr relay `npm run dev` starts (scripts/dev.mjs); the page reaches it as /nostr on its
// own origin, so a phone needs only the one HTTPS address. (The iroh relay
// is not proxied: its handshake signs the relay's own URL, so pages on this PC use it directly.)
const local = (name: string, port: string | undefined) =>
  port
    ? {
        [`/${name}`]: {
          target: `http://127.0.0.1:${port}`,
          ws: true,
          rewrite: (p: string) => p.slice(name.length + 1) || '/',
        },
      }
    : {};

// One version number for the web and desktop apps, shown in Settings > About.
const { version } = JSON.parse(
  readFileSync(new URL('../desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8'),
) as { version: string };

// The Content-Security-Policy goes into builds only (the dev server needs inline scripts of its own),
// as a <meta> tag, so it holds on any static host: no server of ours sends headers.
const csp = (desktop: boolean, publicSignal: string[]): Plugin => ({
  name: 'bloop-csp',
  apply: 'build',
  transformIndexHtml: () => [
    {
      tag: 'meta',
      attrs: {
        'http-equiv': 'Content-Security-Policy',
        content: contentSecurityPolicy({ desktop, publicSignal, meta: true }),
      },
      injectTo: 'head-prepend',
    },
    { tag: 'meta', attrs: { name: 'referrer', content: 'no-referrer' }, injectTo: 'head-prepend' },
  ],
});

// `npm run dev:phone` (mode "phone"): phones on your Wi-Fi need HTTPS, because crypto, storage and
// the service worker only work on secure pages. localhost counts as secure, so plain dev stays HTTP.
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, fileURLToPath(new URL('.', import.meta.url)), 'VITE_');
  const desktop = process.env.VITE_TAURI === '1';
  // `npm run build:single`: one html file with everything inside (vite/single.ts).
  const single = process.env.VITE_SINGLE === '1';
  // The Nostr relays and iroh relays a build reaches, as `lib/env.ts` picks them.
  const publicSignal = [
    ...signalList(env.VITE_NOSTR_RELAYS, PUBLIC_NOSTR_RELAYS),
    ...signalList(env.VITE_IROH_RELAYS, PUBLIC_IROH_RELAYS),
  ];
  return {
    define: { __APP_VERSION__: JSON.stringify(version) },
    // `vite preview` also sends the policy as a header, with what a <meta> tag can't say (e2e/csp.ts).
    preview: { headers: securityHeaders(publicSignal) },
    plugins: [
      ...(single
        ? [
            inlineWorkers(),
            singleFile(new URL('./public/', import.meta.url), (inlineScripts) =>
              contentSecurityPolicy({ publicSignal, inlineScripts }),
            ),
          ]
        : [csp(desktop, publicSignal)]),
      ...(mode === 'phone' ? [basicSsl()] : []),
      react(),
      tailwind(),
      VitePWA({
        // Tauri serves the app itself from disk, so no service worker there (`build:tauri` sets this).
        disable: process.env.VITE_TAURI === '1' || single,
        // A new version waits until the person taps Update (see lib/updates.ts, which registers it).
        registerType: 'prompt',
        injectRegister: false,
        workbox: {
          globPatterns: ['**/*.{js,css,html,wasm,woff2,svg,png,mp3}'],
          navigateFallback: '/index.html',
          importScripts: ['/notification-click.js'],
          // Latin fonts only: other scripts load on demand instead of being precached.
          globIgnores: ['**/*-{cyrillic,cyrillic-ext,vietnamese,greek,greek-ext}-*'],
        },
        manifest: {
          name: 'bloop',
          short_name: 'bloop',
          description: 'Send files, text and chat between your devices. End-to-end encrypted.',
          // The manifest has one theme colour; the page's <meta name="theme-color"> tags switch per theme.
          theme_color: '#0b0b10',
          background_color: '#0b0b10',
          display: 'standalone',
          start_url: '/',
          icons: [
            { src: '/icon-192.png', sizes: '192x192', type: 'image/png' },
            { src: '/icon-512.png', sizes: '512x512', type: 'image/png' },
            { src: '/icon-512.png', sizes: '512x512', type: 'image/png', purpose: 'maskable' },
          ],
        },
      }),
    ],
    // Signaling goes through the dev server, so the page and the relay share one origin and one certificate.
    server: {
      proxy: local('nostr', process.env.NOSTR_PORT),
      // Transformed as the server starts, not on the first visit: an invite link's first join
      // would otherwise wait for the room screen and its signaling to be compiled module by module.
      warmup: {
        clientFiles: [
          './src/ui/Room.tsx',
          './src/transport/nostr/socket.ts',
          './src/transport/nostr/lobby.ts',
          './src/lib/pake.ts',
        ],
      },
    },
    // A page opened from disk can start only classic workers: module ones are refused there.
    worker: single
      ? { format: 'iife', rollupOptions: { output: { codeSplitting: false } } }
      : { format: 'es' },
    // Workers are scanned too. Otherwise a dependency used only in a worker (hash-wasm) is found mid-session,
    // the dev server swaps its prebuilt dependencies, and a module fetched at that moment fails to load.
    optimizeDeps: { entries: ['index.html', 'src/**/*.worker.ts'] },
    // The single file holds every asset as a data: URL, in one chunk.
    ...(single && { publicDir: false }),
    build: {
      target: 'es2022',
      // The desktop app also serves the LAN Boost page to phones (native/boost/), from its bundle.
      ...(desktop && {
        rollupOptions: {
          input: {
            index: fileURLToPath(new URL('./index.html', import.meta.url)),
            boost: fileURLToPath(new URL('./boost.html', import.meta.url)),
          },
        },
      }),
      ...(single && {
        assetsInlineLimit: Number.MAX_SAFE_INTEGER,
        cssCodeSplit: false,
        rollupOptions: { output: { codeSplitting: false } },
      }),
    },
  };
});
