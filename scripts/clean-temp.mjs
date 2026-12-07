// `npm run clean:temp`: deletes the `bloop-*` folders tests and scripts have left in the OS temp folder.
import { readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export function cleanTemp(dir = tmpdir()) {
  let removed = 0;
  const kept = [];
  for (const name of readdirSync(dir).filter((n) => n.startsWith('bloop-')))
    try {
      rmSync(join(dir, name), { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
      removed++;
    } catch {
      kept.push(name);
    }
  return { removed, kept };
}

if (process.argv[1]?.endsWith('clean-temp.mjs')) {
  const { removed, kept } = cleanTemp();
  console.log(`Removed ${removed} bloop temp folders.`);
  if (kept.length) console.log(`Still in use, so left: ${kept.join(', ')}`);
}
