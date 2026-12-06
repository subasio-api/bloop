import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwind from '@tailwindcss/vite';
import { VitePWA } from 'vite-plugin-pwa';
import basicSsl from '@vitejs/plugin-basic-ssl';

// `npm run dev:phone` (mode "phone"): phones on your Wi-Fi need HTTPS, because crypto, storage and
// the service worker only work on secure pages. localhost counts as secure, so plain dev stays HTTP.
export default defineConfig(({ mode }) => ({
  plugins: [
    ...(mode === 'phone' ? [basicSsl()] : []),
    react(),
    tailwind(),
    VitePWA({
      registerType: 'autoUpdate',
      workbox: { globPatterns: ['**/*.{js,css,html,wasm,woff2,svg,png}'], navigateFallback: '/index.html' },
      manifest: {
        name: 'Bloop',
        short_name: 'Bloop',
        description: 'Send files, text and chat between your devices. End-to-end encrypted.',
        theme_color: '#0b0d1a',
        background_color: '#0b0d1a',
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
  server: { proxy: { '/parties': { target: 'http://localhost:8787', ws: true }, '/ice': 'http://localhost:8787' } },
  worker: { format: 'es' },
  build: { target: 'es2022' },
}));
