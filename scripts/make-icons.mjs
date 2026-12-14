// Every app icon comes from ONE master: web/public/icon.svg (ink tile, fiber-prism edge, geometric lowercase "b").
// This writes the PWA and touch icons, the 1024px source, and then the desktop set (.ico, .icns, sizes, tray)
// with `tauri icon`. The wordmark in the app is type, not an image.
// Run (sharp is not a dependency of the project): npm i --no-save sharp && node scripts/make-icons.mjs
import fs from 'node:fs';
import { execFileSync } from 'node:child_process';
import sharp from 'sharp';

const master = fs.readFileSync('web/public/icon.svg', 'utf8');
// Maskable and square variants: the platform rounds them, so the tile goes edge to edge.
const square = master.replace('rx="14"', 'rx="0"').replace('rx="12.5"', 'rx="0"');
const png = (svg, size, out) =>
  sharp(Buffer.from(svg), { density: 384 }).resize(size, size).png().toFile(out);

await png(master, 192, 'web/public/icon-192.png');
await png(square, 512, 'web/public/icon-512.png');
await png(master, 1024, 'desktop/src-tauri/icons/source.png');
execFileSync('npx', ['tauri', 'icon', 'src-tauri/icons/source.png', '--output', 'src-tauri/icons'], {
  cwd: 'desktop',
  stdio: 'inherit',
  shell: true,
});
console.log('icons written from web/public/icon.svg');
