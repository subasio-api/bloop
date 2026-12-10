// Finding and ending this project's dev server processes. Used by `npm run dev` and `npm run stop`.
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

export const ROOT = fileURLToPath(new URL('..', import.meta.url)).replace(/[\\/]$/, '');

/** What a dev server runs from node_modules: Vite, wrangler and the Worker runtime it starts. */
const SERVER = '(vite/bin/|wrangler/|@cloudflare/workerd|miniflare/)';

/** One spelling for a path in a command line: forward slashes, no `.bin/..` detour, no case. */
const normal = (s) =>
  s
    .replace(/[\\/]+/g, '/')
    .replace(/\/\.bin\/\.\.\//g, '/')
    .toLowerCase();

/** Every process on this computer: { pid, ppid, command }. */
export function listProcesses() {
  const options = { encoding: 'utf8', maxBuffer: 1 << 26 };
  if (process.platform === 'win32') {
    const query =
      'Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,CommandLine | ConvertTo-Json -Compress';
    return JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', query], options)).map(
      (p) => ({ pid: p.ProcessId, ppid: p.ParentProcessId, command: p.CommandLine ?? '' }),
    );
  }
  return execFileSync('ps', ['-A', '-o', 'pid=,ppid=,command='], options)
    .split('\n')
    .map((line) => /^\s*(\d+)\s+(\d+)\s+(.*)$/.exec(line))
    .filter(Boolean)
    .map(([, pid, ppid, command]) => ({ pid: Number(pid), ppid: Number(ppid), command }));
}

/**
 * The processes that belong to a dev server of the project in `root`: its servers, and everything they
 * started. Never `self` or the processes that started it.
 */
export function devProcesses(list, root = ROOT, self = process.pid) {
  const byPid = new Map(list.map((p) => [p.pid, p]));
  const mine = new Set();
  for (let pid = self; byPid.has(pid) && !mine.has(pid); pid = byPid.get(pid).ppid) mine.add(pid);

  const escaped = normal(root).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const server = new RegExp(`${escaped}/node_modules/${SERVER}`);
  // The tests' local Nostr relay and tracker, started from the project folder with a relative path.
  const signal = /node(\.exe)?"? e2e\/signalservers\.ts\b/;
  // The tests' local iroh relay (`net/examples/test_relay.rs`): cargo, and the program it built here.
  const relay = new RegExp(
    `cargo(\\.exe)?"? run [^"]*--example test_relay --manifest-path net/cargo\\.toml|${escaped}/net/target/[^ "]*/examples/test_relay\\b`,
  );
  const ours = (c) => server.test(c) || signal.test(c) || relay.test(c);
  const found = new Set(list.filter((p) => !mine.has(p.pid) && ours(normal(p.command))).map((p) => p.pid));
  for (let grew = true; grew; ) {
    grew = false;
    for (const p of list)
      if (!found.has(p.pid) && !mine.has(p.pid) && found.has(p.ppid)) {
        found.add(p.pid);
        grew = true;
      }
  }
  return list.filter((p) => found.has(p.pid));
}

/** Ends a process and everything it started. One that is already gone is not an error. */
export function killTree(pid) {
  try {
    if (process.platform === 'win32')
      execFileSync('taskkill', ['/pid', String(pid), '/t', '/f'], { stdio: 'ignore' });
    // Negative: the whole process group, for a child that was started as the head of its own.
    else
      try {
        process.kill(-pid, 'SIGKILL');
      } catch {
        process.kill(pid, 'SIGKILL');
      }
  } catch {
    /* already gone */
  }
}
