// Runs the native transfer benchmark and appends its numbers to BENCHMARKS.md.
// Usage: node scripts/record-bench.mjs [MiB] [label]   (or: npm run bench:record)
import { spawnSync } from 'node:child_process'
import { appendFileSync, existsSync, writeFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const mib = process.argv[2] ?? '1024'
const label = process.argv[3] ?? 'native loopback'

const run = spawnSync(
  'cargo',
  ['run', '--release', '--manifest-path', 'net/Cargo.toml', '--example', 'native_bench', '--', mib],
  { cwd: root, encoding: 'utf8', timeout: 9 * 60 * 1000 },
)
if (run.status !== 0) {
  console.error(run.stdout, run.stderr)
  process.exit(1)
}
const rows = run.stdout.split('\n').filter((l) => /MB\/s/.test(l))
if (rows.length === 0) {
  console.error('no benchmark rows found')
  process.exit(1)
}

const file = join(root, 'BENCHMARKS.md')
if (!existsSync(file)) writeFileSync(file, '# Benchmarks\n\nMeasured numbers, newest last. Loopback on one PC, so disk and CPU bound, not network.\n')
const date = new Date().toISOString().slice(0, 10)
appendFileSync(file, `\n## ${label}, ${mib} MiB (${date})\n\n\`\`\`\n${rows.join('\n')}\n\`\`\`\n`)
console.log(rows.join('\n'))
