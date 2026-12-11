// Runs `cargo audit --deny warnings` on the Rust lockfiles. net/ ignores only the advisories
// written down, each with its reason, in net/audit.toml (cargo-audit's config format; it would
// read it only from net/.cargo/, so the ids are passed here). Usage: npm run audit
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')

/** The advisory ids in an audit.toml's `ignore = [...]`, comments skipped. */
export function ignoredIds(toml) {
  const code = toml
    .split('\n')
    .map((line) => line.replace(/#.*$/, ''))
    .join('\n')
  const list = /ignore\s*=\s*\[([^\]]*)\]/.exec(code)
  if (!list) return []
  return [...list[1].matchAll(/"([^"]+)"/g)].map((m) => m[1])
}

function audit(lock, ignore) {
  const args = ['audit', '--deny', 'warnings', '--file', lock, ...ignore.flatMap((id) => ['--ignore', id])]
  console.log(`cargo ${args.join(' ')}`)
  const run = spawnSync('cargo', args, { cwd: root, stdio: 'inherit', timeout: 5 * 60 * 1000 })
  return run.status === 0
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const ignore = ignoredIds(readFileSync(join(root, 'net', 'audit.toml'), 'utf8'))
  const ok = [audit('filelayer/Cargo.lock', []), audit('net/Cargo.lock', ignore)].every(Boolean)
  process.exit(ok ? 0 : 1)
}
