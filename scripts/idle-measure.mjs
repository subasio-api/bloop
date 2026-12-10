// Launches the built Windows app hidden in the tray (as the login entry does) and measures its idle
// CPU and memory across the app and the WebView2 processes under it.
//   node scripts/idle-measure.mjs [path\to\bloop-desktop.exe] [seconds]
// Default exe: <CARGO_TARGET_DIR>\release\bloop-desktop.exe or desktop\src-tauri\target\release\.
// Side effects it undoes: the first start turns "launch at login" on, so any login entry that
// appears while it runs is removed again and the two marker files it writes are deleted, but only
// when they did not exist before (an installed copy keeps its own).
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { cpus } from 'node:os';

if (process.platform !== 'win32') {
  console.error('idle-measure: Windows only (it launches the built .exe).');
  process.exit(2);
}

const target = process.env.CARGO_TARGET_DIR ?? resolve('desktop/src-tauri/target');
const exe = resolve(process.argv[2] ?? join(target, 'release', 'bloop-desktop.exe'));
const seconds = Number(process.argv[3] ?? 60);
const WARM_MS = 20_000;
if (!existsSync(exe)) {
  console.error(`idle-measure: ${exe} not found (build with: npx tauri build).`);
  process.exit(2);
}

const RUN_KEY = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run';
const runValues = () =>
  new Set(
    (spawnSync('reg', ['query', RUN_KEY], { encoding: 'utf8' }).stdout ?? '')
      .split(/\r?\n/)
      .map((l) => l.trim().split(/\s{2,}/)[0])
      .filter((n) => n && !n.startsWith('HKEY_')),
  );
const markers = ['autostart-defaulted', 'autostart-explained'].map((n) =>
  join(process.env.APPDATA ?? '', 'app.bloop.desktop', n),
);
const hadMarker = markers.map((m) => existsSync(m));
const before = runValues();

/** Working set (bytes) and CPU time (seconds) of the process and everything under it. */
function sample(pid) {
  const script = `
    $all = Get-CimInstance Win32_Process
    $ids = New-Object System.Collections.Generic.HashSet[uint32]
    [void]$ids.Add(${pid})
    do { $n = $ids.Count
      foreach ($p in $all) { if ($ids.Contains([uint32]$p.ParentProcessId)) { [void]$ids.Add([uint32]$p.ProcessId) } }
    } while ($ids.Count -ne $n)
    $mine = $all | Where-Object { $ids.Contains([uint32]$_.ProcessId) }
    $ws = ($mine | Measure-Object WorkingSetSize -Sum).Sum
    $cpu = ($mine | ForEach-Object { $_.UserModeTime + $_.KernelModeTime } | Measure-Object -Sum).Sum / 1e7
    "$ws $cpu $($mine.Count)"`;
  const out = spawnSync('powershell', ['-NoProfile', '-Command', script], { encoding: 'utf8' });
  const [ws, cpu, count] = out.stdout.trim().split(' ').map(Number);
  return { ws, cpu, count };
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const child = spawn(exe, ['--hidden'], { stdio: 'ignore' });
let exited = null;
child.on('exit', (code) => (exited = code));

try {
  await sleep(WARM_MS);
  if (exited !== null) {
    throw new Error(
      `the app exited with ${exited} during start-up (is another copy already running? it is a single-instance app)`,
    );
  }
  const a = sample(child.pid);
  const t0 = Date.now();
  await sleep(seconds * 1000);
  if (exited !== null) throw new Error(`the app exited with ${exited} while measuring`);
  const b = sample(child.pid);
  const wall = (Date.now() - t0) / 1000;
  const cores = cpus().length;
  const cpuPct = ((b.cpu - a.cpu) / wall) * 100;
  console.log(
    JSON.stringify(
      {
        processes: b.count,
        seconds: Math.round(wall),
        idleCpuPercentOfOneCore: Number(cpuPct.toFixed(2)),
        idleCpuPercentOfAllCores: Number((cpuPct / cores).toFixed(3)),
        ramMiB: Math.round(b.ws / 1048576),
      },
      null,
      2,
    ),
  );
} finally {
  spawnSync('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore' });
  for (const name of runValues()) {
    if (!before.has(name)) spawnSync('reg', ['delete', RUN_KEY, '/v', name, '/f'], { stdio: 'ignore' });
  }
  markers.forEach((m, i) => {
    if (!hadMarker[i]) rmSync(m, { force: true });
  });
}
