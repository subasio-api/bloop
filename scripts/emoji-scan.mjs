import fs from 'node:fs';
import path from 'node:path';
const re = /\p{Extended_Pictographic}|️|⃣/u;
function walk(p) {
  if (!fs.existsSync(p)) return;
  const s = fs.statSync(p);
  if (s.isDirectory()) {
    if (/node_modules|pkg$/.test(p)) return;
    for (const f of fs.readdirSync(p)) walk(path.join(p, f));
  } else if (/\.(tsx?|css|html|webmanifest|json|svg|md|mjs)$/.test(p)) {
    fs.readFileSync(p, 'utf8')
      .split('\n')
      .forEach((l, i) => {
        if (re.test(l)) console.log(p + ':' + (i + 1) + ': ' + l.trim().slice(0, 110));
      });
  }
}
for (const p of process.argv.slice(2)) walk(p);
