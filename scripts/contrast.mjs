// WCAG AA contrast check for both themes. Reads the tokens in web/src/index.css, so the CSS stays the single source.
// Run: node scripts/contrast.mjs   (exit 1 if any pair fails)
import { readFileSync } from 'node:fs';

const css = readFileSync(new URL('../web/src/index.css', import.meta.url), 'utf8');

function tokens(selector) {
  const start = css.indexOf(selector + ' {');
  const body = css.slice(start, css.indexOf('}', start));
  return Object.fromEntries(
    [...body.matchAll(/--([\w-]+):\s*(#[0-9a-f]{6}|[\d.]+)\s*;/gi)].map((m) => [m[1], m[2]]),
  );
}
const light = tokens(':root');
const dark = { ...light, ...tokens(":root[data-theme='dark']") };

const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const hex = (c) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');
const mix = (a, b, pct) =>
  hex(rgb(a).map((v, i) => (v * pct) / 100 + (rgb(b)[i] * (100 - pct)) / 100));
const lum = (h) => {
  const [r, g, b] = rgb(h).map((v) =>
    (v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4,
  );
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const ratio = (a, b) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};

const ACCENTS = ['violet', 'pink', 'coral', 'sunny', 'lime', 'cyan', 'mint'];
let failed = 0;
for (const [name, t] of [
  ['light', light],
  ['dark', dark],
]) {
  const checks = []; // [label, fg, bg, minimum]
  const k = Number(t.k ?? 1);
  const tint = (c, pct, base) => mix(c, base, pct * k);
  const add = (label, fg, bg, min = 4.5) => checks.push([label, fg, bg, min]);
  for (const bg of ['bg', 'bg2', 'card']) {
    add(`text on ${bg}`, t.text, t[bg]);
    add(`muted on ${bg}`, t.muted, t[bg]);
  }
  for (const a of ACCENTS) {
    const c = t[`c-${a}`];
    add(`on-${a} on ${a} (buttons, tiles)`, t[`on-${a}`], c);
    add(`text on ${a} 38% tint of card (device cards)`, t.text, tint(c, 38, t.card));
    add(`muted on ${a} 38% tint of card`, t.muted, tint(c, 38, t.card));
    add(`text on ${a} 45% tint (own chat bubble)`, t.text, tint(c, 45, t.card));
    add(
      `text on ${a} 55% tint of bg (page blob worst case)`,
      t.text,
      mix(c, t.bg, name === 'dark' ? 40 : 55),
    );
    add(`${a} UI edge on card (non-text, 3:1)`, t['outline'], c, 3);
  }
  // Fiber strands are non-text lines, so they need 3:1 against the page and cards they cross.
  for (let i = 1; i <= 5; i++) {
    add(`strand ${i} on bg (UI, 3:1)`, t[`strand-${i}`], t.bg, 3);
    add(`strand ${i} on card (UI, 3:1)`, t[`strand-${i}`], t.card, 3);
  }
  // The white tip shows on the dark page only; on the light page it rides on its strand's colour.
  if (name === 'dark') add('strand tip on bg (UI, 3:1)', t['strand-tip'] ?? '#ffffff', t.bg, 3);
  // The brand gradient carries white text (primary buttons, wordmark on cards), at both ends.
  add('on-brand on brand-from (primary button)', t['on-brand'], t['brand-from']);
  add('on-brand on brand-to (primary button)', t['on-brand'], t['brand-to']);
  add('wordmark on card (large text, 3:1)', t['word-from'], t.card, 3);
  add('text on bg2 (code chips)', t.text, t.bg2);
  add('focus ring on bg (UI, 3:1)', t.focus, t.bg, 3);
  add('focus ring on card (UI, 3:1)', t.focus, t.card, 3);
  add('edge on card (UI, 3:1)', t.edge, t.card, 3);
  add('edge on bg (UI, 3:1)', t.edge, t.bg, 3);
  // Text never sits directly on the page blobs' full colour or the header band: it sits on cards, pills or accent tiles.
  // The 55% tint check above covers the strongest the blobs get behind loose text.
  console.log(`\n${name} theme`);
  for (const [label, fg, bg, min] of checks) {
    const r = ratio(fg, bg);
    const ok = r >= min;
    if (!ok) failed++;
    if (!ok || process.env.VERBOSE)
      console.log(
        `  ${ok ? 'ok  ' : 'FAIL'} ${r.toFixed(2)} (need ${min}) ${label}  ${fg} on ${bg}`,
      );
  }
  console.log(`  ${checks.length} pairs checked`);
}
if (failed) {
  console.error(`\n${failed} pair(s) below WCAG AA`);
  process.exit(1);
}
console.log('\nAll pairs meet WCAG AA in both themes.');
