// Runs a command for GitHub's checks: node scripts/say-why.mjs "cargo test --locked".
// If it fails, what matters of its words goes onto the page of the run, where nobody has to
// sign in to read it.
import { spawn } from "node:child_process";

const command = process.argv[2];
let said = "";
const child = spawn(command, {
  shell: true,
  stdio: ["ignore", "pipe", "pipe"],
});
for (const [from, to] of [
  [child.stdout, process.stdout],
  [child.stderr, process.stderr],
])
  from.on("data", (d) => {
    to.write(d);
    said = (said + d).slice(-4_000_000);
  });
child.on("close", (code) => {
  if (code) {
    const lines = said.replace(/\x1b\[[0-9;]*[A-Za-z]/g, "").split(/\r?\n/);
    const wrong = /^error|panicked at|^test .*FAILED|^failures:|Error:/;
    const keep = new Set();
    lines.forEach((line, i) => {
      if (wrong.test(line) && keep.size < 160)
        for (let n = i; n < i + 12 && n < lines.length; n++) keep.add(n);
    });
    for (let n = Math.max(0, lines.length - 25); n < lines.length; n++)
      keep.add(n);
    const words = [...keep]
      .sort((a, b) => a - b)
      .map((n) => lines[n].slice(0, 400))
      .join("\n");
    // Each note holds about 4,000 letters.
    for (let at = 0; at < Math.min(words.length, 24_000); at += 3_800) {
      const part = words.slice(at, at + 3_800);
      const safe = part.replaceAll("%", "%25").replaceAll("\n", "%0A");
      console.log(`::error title=${command.slice(0, 60)}::${safe}`);
    }
  }
  process.exit(code ?? 1);
});
