// Starts bloop and real browsers the way a person does. The browsers are launched as ordinary processes
// (a fresh on-disk profile and a debugging port, nothing else), so Playwright adds none of its own flags.
import { spawn, execFileSync, type ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { chromium, type Browser, type BrowserContext, type Page } from '@playwright/test';
// @ts-expect-error plain .mjs script, no types
import { killTree as killPid, listProcesses, onProfile } from '../../scripts/procs.mjs';

const PF = process.env.ProgramFiles ?? 'C:/Program Files';
const PF86 = process.env['ProgramFiles(x86)'] ?? 'C:/Program Files (x86)';
const LOCAL = process.env.LOCALAPPDATA ?? '';

const PATHS = {
  edge: [
    join(PF86, 'Microsoft/Edge/Application/msedge.exe'),
    join(PF, 'Microsoft/Edge/Application/msedge.exe'),
    '/usr/bin/microsoft-edge',
  ],
  brave: [
    process.env.BRAVE_PATH ?? '',
    join(PF, 'BraveSoftware/Brave-Browser/Application/brave.exe'),
    join(LOCAL, 'BraveSoftware/Brave-Browser/Application/brave.exe'),
    '/usr/bin/brave-browser',
  ],
  chrome: [
    join(PF, 'Google/Chrome/Application/chrome.exe'),
    join(LOCAL, 'Google/Chrome/Application/chrome.exe'),
    '/usr/bin/google-chrome',
  ],
};

export type BrowserName = keyof typeof PATHS;
export const browserPath = (name: BrowserName) => PATHS[name].find((p) => p && existsSync(p));

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Ends a process and everything it started. */
function killTree(child: ChildProcess) {
  if (child.pid === undefined || child.exitCode !== null) return;
  try {
    if (process.platform === 'win32')
      execFileSync('taskkill', ['/pid', String(child.pid), '/t', '/f'], { stdio: 'ignore' });
    else process.kill(-child.pid, 'SIGKILL');
  } catch {
    /* already gone */
  }
}

/**
 * Browsers and dev servers still running. A test that hits its time limit never reaches its own `close()`
 * or `stop()`, so whatever is left goes when the test worker exits (`npm run stop` also finds browsers on
 * `bloop-*` profiles, for a worker that was killed outright).
 */
const running = new Set<ChildProcess>();
const profiles = new Set<string>();
process.once('exit', () => {
  running.forEach(killTree);
  profiles.forEach(killProfile);
});

/** Ends every process on a browser profile: the browser may have started itself again under a new one. */
function killProfile(dir: string) {
  profiles.delete(dir);
  try {
    for (const p of onProfile(listProcesses(), dir) as { pid: number }[]) killPid(p.pid);
  } catch (e) {
    console.warn(`bloop human: could not list processes on ${dir}: ${(e as Error).message}`);
  }
}

/**
 * Temp folders should go even while a dying process still holds a file for a moment. A browser that
 * holds one longer (Brave, Edge: `EPERM`) leaves it for `npm run clean:temp`: cleanup never fails a test.
 */
export function removeDir(dir: string) {
  try {
    // Node waits retryDelay × attempt between tries: 5 tries is 3.75 s. (20 was 52 s per folder.)
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 250 });
  } catch (e) {
    console.warn(`bloop human: left ${dir} (${(e as Error).message}); npm run clean:temp removes it`);
  }
}

export interface DevServer {
  url: string;
  log(): string;
  stop(): void;
}

/** `npm run dev` or `npm run dev:phone`, as typed in a terminal. Resolves with the address it prints. */
export async function startDev(script: 'dev' | 'dev:phone'): Promise<DevServer> {
  const child = spawn(`npm run ${script}`, {
    shell: true,
    detached: process.platform !== 'win32',
    env: { ...process.env, FORCE_COLOR: '0' },
  });
  running.add(child);
  child.once('exit', () => running.delete(child));
  let out = '';
  child.stdout.on('data', (d) => (out += d));
  child.stderr.on('data', (d) => (out += d));
  const wanted =
    script === 'dev'
      ? /Local:\s+(http:\/\/localhost:\d+)/
      : /Network:\s+(https:\/\/(?:192\.168|10|172\.(?:1[6-9]|2\d|3[01]))\.[\d.]+:\d+)/;
  const server = { log: () => out, stop: () => killTree(child) };
  for (const end = Date.now() + 90_000; Date.now() < end; await pause(250)) {
    // eslint-disable-next-line no-control-regex
    const plain = out.replace(/\x1b\[[\d;]*m/g, '');
    const url = wanted.exec(plain)?.[1];
    if (url && /Ready on /.test(plain)) return { url, ...server };
    if (child.exitCode !== null) break;
  }
  server.stop();
  throw new Error(`npm run ${script} did not come up:\n${out}`);
}

export interface Person {
  name: string;
  page: Page;
  context: BrowserContext;
  /** Console lines and page errors, for the failure report. */
  console: string[];
  close(): Promise<void>;
}

/** A real browser with a brand-new profile on disk, as if someone just installed it. */
export async function person(
  browser: BrowserName,
  name: string,
  /** Settings the person has changed in this browser (its own Preferences file). */
  preferences?: object,
): Promise<Person> {
  const exe = browserPath(browser);
  if (!exe) throw new Error(`${browser} is not installed`);
  const profile = mkdtempSync(join(tmpdir(), `bloop-human-${browser}-`));
  profiles.add(profile);
  if (preferences) {
    mkdirSync(join(profile, 'Default'));
    writeFileSync(join(profile, 'Default', 'Preferences'), JSON.stringify(preferences));
  }
  const child = spawn(
    exe,
    [
      `--user-data-dir=${profile}`,
      '--remote-debugging-port=0',
      '--no-first-run',
      '--no-default-browser-check',
      ...(process.env.HUMAN_HEADLESS ? ['--headless=new'] : []),
      'about:blank',
    ],
    { stdio: 'ignore', detached: process.platform !== 'win32' },
  );
  running.add(child);
  child.once('exit', () => running.delete(child));
  let connection: Browser | undefined;
  const close = async () => {
    await connection?.close().catch(() => {});
    killTree(child);
    killProfile(profile);
    await pause(500);
    removeDir(profile);
  };
  try {
    const portFile = join(profile, 'DevToolsActivePort');
    for (const end = Date.now() + 30_000; !existsSync(portFile); await pause(100))
      if (Date.now() > end) throw new Error(`${browser} did not start`);
    await pause(200);
    const port = readFileSync(portFile, 'utf8').split('\n')[0];
    connection = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
    const context = connection.contexts()[0];
    const page = context.pages()[0] ?? (await context.newPage());
    const lines: string[] = [];
    page.on('console', (m) => lines.push(`${m.type()}: ${m.text()}`));
    page.on('pageerror', (e) => lines.push(`pageerror: ${e.message}`));
    return { name, page, context, console: lines, close };
  } catch (e) {
    await close();
    throw e;
  }
}
