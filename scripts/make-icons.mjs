// Draws the Bloop mark (fiber-optic strands converging into a bright dot) and writes the favicon,
// wordmark, PWA icons and the 1024px source for the desktop icons. Run: node scripts/make-icons.mjs
import fs from 'node:fs';
import sharp from 'sharp';

const BG = '#0f0c29';
const strands = [
  'M2 10C20 10 28 26 44 32',
  'M2 22C18 22 28 30 44 32',
  'M2 42C18 42 28 34 44 32',
  'M2 54C20 54 28 38 44 32',
  'M2 32C16 32 30 32 44 32',
];
const defs = `<defs>
<linearGradient id="s" x1="0" x2="1"><stop offset="0" stop-color="#7c4dff" stop-opacity="0.35"/><stop offset="0.6" stop-color="#22c7f0"/><stop offset="1" stop-color="#2ee6b8"/></linearGradient>
<radialGradient id="d"><stop offset="0" stop-color="#fff"/><stop offset="0.45" stop-color="#bff6ff"/><stop offset="1" stop-color="#22c7f0" stop-opacity="0"/></radialGradient></defs>`;
const mark = `<g fill="none" stroke="url(#s)" stroke-width="3" stroke-linecap="round">${strands.map((d) => `<path d="${d}"/>`).join('')}</g><circle cx="46" cy="32" r="15" fill="url(#d)"/><circle cx="46" cy="32" r="6.5" fill="#fff"/>`;
// The mark sits in the middle of the 64 grid so maskable icons keep it inside the safe zone.
const icon = (round) =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${defs}<rect width="64" height="64" rx="${round ? 14 : 0}" fill="${BG}"/><g transform="translate(8.5 12) scale(0.76)">${mark}</g></svg>`;

fs.writeFileSync('web/public/icon.svg', icon(true));
fs.writeFileSync(
  'web/public/wordmark.svg',
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 220 64">${defs}${mark}<text x="70" y="44" font-family="Fredoka, Nunito, system-ui, sans-serif" font-size="34" font-weight="700" fill="#7c4dff">bloop</text></svg>`,
);
const png = (svg, size, out) =>
  sharp(Buffer.from(svg), { density: 384 }).resize(size, size).png().toFile(out);
await png(icon(true), 192, 'web/public/icon-192.png');
await png(icon(false), 512, 'web/public/icon-512.png');
await png(icon(true), 1024, 'desktop/src-tauri/icons/source.png');
console.log('icons written');
