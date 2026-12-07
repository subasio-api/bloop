import { readFileSync } from 'node:fs';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwind from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';
import basicSsl from '@vitejs/plugin-basic-ssl';

// Port of the local signaling server (`wrangler dev`). Override with SIGNAL_PORT if 8787 is taken.
const SIGNAL_PORT = process.env.SIGNAL_PORT ?? '8787';

// One version number for the web and desktop apps, shown in Settings > About.
const { version } = JSON.parse(
  readFileSync(new URL('../desktop/src-tauri/tauri.conf.json', import.meta.url), 'utf8'),
) as { version: string };

// `npm run dev:phone` (mode "phone"): phones on your Wi-Fi need HTTPS, because crypto, storage and
// the service worker only work on secure pages. localhost counts as secure, so plain dev stays HTTP.
export default defineConfig(({ mode }) => ({
  define: { __APP_VERSION__: JSON.stringify(version) },
  plugins: [
    ...(mode === 'phone' ? [basicSsl()] : []),
    react(),
    tailwind(),
    VitePWA({
      // Tauri serves the app itself from disk, so no service worker there (`build:tauri` sets this).
      disable: process.env.VITE_TAURI === '1',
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
  // Signaling goes through the dev server, so the page and the room share one origin and one certificate.
  server: {
    proxy: {
      '/parties': { target: `http://127.0.0.1:${SIGNAL_PORT}`, ws: true },
      '/ice': `http://127.0.0.1:${SIGNAL_PORT}`,
    },
  },
  worker: { format: 'es' },
  build: { target: 'es2022' },
}));
