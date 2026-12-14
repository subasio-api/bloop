// Runs a benchmark and appends its numbers to BENCHMARKS.md, the only thing that writes that file.
// Usage (or: npm run bench:record -- <args>):
//   node scripts/record-bench.mjs [MiB] [label]        native transfer (net/examples/native_bench)
//   node scripts/record-bench.mjs browser              browser speed, CPU and memory (npm run bench)
//   node scripts/record-bench.mjs boost                LAN Boost page, up and down (npm run bench:boost)
//   node scripts/record-bench.mjs budget               bundle sizes and first screen (npm run budget)
//   node scripts/record-bench.mjs idle <exe> [seconds] the built Windows app idle in the tray
import { spawnSync } from 'node:child_process'
import { appendFileSync, existsSync, writeFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const [mode, ...rest] = process.argv.slice(2)

/** Runs a program, or an npm script when given only its name; its output, or exit 1 if it failed. */
function run(cmd, args) {
  const options = { cwd: root, encoding: 'utf8', timeout: 9 * 60 * 1000, maxBuffer: 64 * 1024 * 1024 }
  const out = args ? spawnSync(cmd, args, options) : spawnSync(`npm run -s ${cmd}`, { ...options, shell: true })
  if (out.status !== 0) {
    console.error(`${out.stdout ?? ''}${out.stderr ?? ''}`.slice(-4000))
    process.exit(1)
  }
  return out.stdout
}

const SOURCES = {
  native(mib = '1024', label = 'native loopback') {
    const args = ['run', '--release', '--manifest-path', 'net/Cargo.toml', '--example', 'native_bench', '--', mib]
    const rows = run('cargo', args).split('\n').filter((l) => /MB\/s/.test(l))
    return { title: `${label}, ${mib} MiB`, rows }
  },
  browser() {
    const keep = /MB\/s|files\/s|CPU,|peak memory/
    const rows = run('bench').split('\n').filter((l) => keep.test(l))
    return { title: 'browser bench, Chromium on loopback (npm run bench)', rows }
  },
  boost() {
    const rows = run('bench:boost').split('\n').filter((l) => /^boost (up|down)/.test(l))
    return { title: 'LAN Boost page on loopback, Chromium and WebKit, no crypto.subtle (npm run bench:boost)', rows }
  },
  budget() {
    const lines = run('budget').split('\n')
    const rows = lines.filter((l) => /^(ok|FAIL|over)\s|Opening a room|First visit|Returning visit/.test(l.trim()))
    return { title: 'budgets, gzipped, and first screen (npm run budget)', rows: rows.map((l) => l.trimEnd()) }
  },
  idle(exe, seconds = '60') {
    if (!exe) {
      console.error('idle needs the built app: record-bench.mjs idle <path to bloop-desktop.exe> [seconds]')
      process.exit(2)
    }
    const out = run(process.execPath, [join(root, 'scripts', 'idle-measure.mjs'), exe, seconds])
    const m = JSON.parse(out.slice(out.indexOf('{')))
    const rows = [
      `idle CPU      ${m.idleCpuPercentOfAllCores}% of all cores (${m.idleCpuPercentOfOneCore}% of one core), ${m.seconds} s`,
      `idle memory   ${m.ramMiB} MiB in ${m.processes} processes (the app and WebView2)`,
    ]
    return { title: 'desktop app hidden in the tray, release build (npm run bench:idle)', rows }
  },
}

const numeric = mode === undefined || /^\d+$/.test(mode)
const source = numeric ? SOURCES.native : SOURCES[mode]
if (!source) {
  console.error(`No source "${mode}". Use a size in MiB, or: ${Object.keys(SOURCES).slice(1).join(', ')}`)
  process.exit(2)
}
const { title, rows } = numeric ? source(...process.argv.slice(2)) : source(...rest)
if (rows.length === 0) {
  console.error('no benchmark rows found')
  process.exit(1)
}

const file = join(root, 'BENCHMARKS.md')
if (!existsSync(file)) writeFileSync(file, '# Benchmarks\n\nMeasured numbers, newest last. Loopback on one PC, so disk and CPU bound, not network.\n')
const date = new Date().toISOString().slice(0, 10)
appendFileSync(file, `\n## ${title} (${date})\n\n\`\`\`\n${rows.join('\n')}\n\`\`\`\n`)
console.log(rows.join('\n'))
