// Prints the size of every chunk of the built web app, then holds it to the budgets (OVERNIGHT.md).
// Exits non-zero when one is over. `npm run budget` builds first.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('../web/dist/', import.meta.url));
const read = (f) => readFileSync(join(dist, f));
const gz = (f) => gzipSync(read(f)).length;
const sum = (files) => files.reduce((n, f) => n + gz(f), 0);
const kb = (n) => (n / 1024).toFixed(1).padStart(7) + ' kB';

// What a first visit downloads: every script index.html loads or preloads.
const html = read('index.html').toString();
const initial = new Set([...html.matchAll(/(?:src|href)="\/([^"]+\.js)"/g)].map((m) => m[1]));
const assets = readdirSync(join(dist, 'assets')).sort();
const scripts = assets.filter((f) => f.endsWith('.js')).map((f) => `assets/${f}`);
const styles = assets.filter((f) => f.endsWith('.css')).map((f) => `assets/${f}`);
const room = scripts.filter((f) => /^assets\/Room-/.test(f));

/** A chunk and everything it imports up front: what the browser has to fetch to run it. */
function withImports(file, seen = new Set()) {
  if (seen.has(file)) return seen;
  seen.add(file);
  for (const [, name] of read(file)
    .toString()
    .matchAll(/(?:from|import)\s*["']\.\/([^"']+\.js)["']/g))
    withImports(`assets/${name}`, seen);
  return seen;
}

console.log('\nSize report (gzipped)');
for (const p of scripts)
  console.log(
    `${initial.has(p) ? 'initial' : 'lazy   '} ${kb(gz(p))}  ${p.slice(7)}  (${kb(statSync(join(dist, p)).size).trim()} raw)`,
  );

const budgets = [
  ['Initial JS', [...initial], 100],
  ['Room chunk', room, 90],
  ['CSS', styles, 25],
];
console.log('\nBudgets (gzipped)');
for (const [name, files, limit] of budgets) {
  const size = sum(files);
  // Nothing to measure means the build changed shape, which must not count as a pass.
  const ok = files.length > 0 && size <= limit * 1024;
  console.log(`${ok ? 'ok  ' : 'OVER'} ${name.padEnd(10)} ${kb(size)}  (limit ${limit} kB)`);
  if (!files.length) console.error(`No ${name} file found in web/dist.`);
  if (!ok) process.exitCode = 1;
}
const enter = room.flatMap((f) => [...withImports(f)]).filter((f) => !initial.has(f));
console.log(`     Opening a room downloads ${kb(sum(enter)).trim()} beyond the first screen.`);
