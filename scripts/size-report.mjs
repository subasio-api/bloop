// Prints the size of the JS a first visit downloads (what index.html loads) and of every lazy chunk.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../web/dist/', import.meta.url));
const html = readFileSync(join(dist, 'index.html'), 'utf8');
const initial = new Set(
  [...html.matchAll(/(?:src|href)="\/(assets\/[^"]+\.js)"/g)].map((m) => m[1]),
);
const gz = (f) => gzipSync(readFileSync(join(dist, f))).length;
const kb = (n) => (n / 1024).toFixed(1).padStart(7) + ' kB';
const files = readdirSync(join(dist, 'assets')).filter((f) => f.endsWith('.js'));
let total = 0;
console.log('\nSize report (gzipped)');
for (const f of files.sort()) {
  const p = `assets/${f}`;
  const isInit = initial.has(p);
  const s = gz(p);
  if (isInit) total += s;
  console.log(
    `${isInit ? 'initial' : 'lazy   '} ${kb(s)}  ${f}  (${kb(statSync(join(dist, p)).size).trim()} raw)`,
  );
}
console.log(`\nInitial JS: ${kb(total).trim()} gzipped (limit 150 kB)`);
if (total > 150 * 1024) {
  console.error('Initial JS is over budget.');
  process.exit(1);
}
