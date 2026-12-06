// Draws the bloop app icon (a lowercase "b" lettermark on the brand gradient) and writes the favicon,
// PWA icons and the 1024px source for the desktop icons. The wordmark in the app is plain type, not an image.
// Run: node scripts/make-icons.mjs
import fs from 'node:fs';
import sharp from 'sharp';

const defs = `<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#6a35f0"/><stop offset="1" stop-color="#2563eb"/></linearGradient></defs>`;
// A rounded "b": a stem and a bowl, drawn as strokes so no font is needed. Centred in the 64 grid for maskable safe zones.
const b = `<g fill="none" stroke="#fff" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"><path d="M24 14V50"/><circle cx="34" cy="38" r="12"/></g>`;
const icon = (round) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${defs}<rect width="64" height="64" rx="${round ? 14 : 0}" fill="url(#g)"/>${b}</svg>`;

fs.writeFileSync('web/public/icon.svg', icon(true));
if (fs.existsSync('web/public/wordmark.svg')) fs.rmSync('web/public/wordmark.svg');
const png = (svg, size, out) =>
  sharp(Buffer.from(svg), { density: 384 }).resize(size, size).png().toFile(out);
await png(icon(true), 192, 'web/public/icon-192.png');
await png(icon(false), 512, 'web/public/icon-512.png');
await png(icon(true), 1024, 'desktop/src-tauri/icons/source.png');
console.log('icons written');
