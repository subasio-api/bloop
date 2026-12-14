// LAN Boost on loopback: the real Boost page (web/boost.html, from the desktop build) in Chromium
// and WebKit (Safari's engine), served by the desktop app's Boost server (examples/boost_serve.rs),
// with crypto.subtle taken away as on a plain http:// page. Sends a file up and fetches one down,
// checks both arrive byte for byte, and prints MB/s (`npm run bench:record -- boost`).
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import {
  createReadStream,
  mkdirSync,
  mkdtempSync,
  openSync,
  rmSync,
  statfsSync,
  writeSync,
  closeSync,
  existsSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, expect, test, webkit, type BrowserType } from '@playwright/test';

const MIB = 1024 * 1024;
const SIZE = Number(process.env.BOOST_MIB ?? 256) * MIB;
const root = resolve(fileURLToPath(new URL('.', import.meta.url)), '../..');
const manifest = join(root, 'desktop/src-tauri/Cargo.toml');
/** The built runner, wherever cargo keeps its target folder (it may be set elsewhere). */
function runner(): string {
  const meta = execFileSync(
    'cargo',
    ['metadata', '--format-version', '1', '--no-deps', '--manifest-path', manifest],
    { cwd: root, encoding: 'utf8' },
  );
  const target = (JSON.parse(meta) as { target_directory: string }).target_directory;
  return join(
    target,
    'release/examples',
    process.platform === 'win32' ? 'boost_serve.exe' : 'boost_serve',
  );
}
let exe = '';
// Release, without the shipped build's whole-program LTO (minutes longer, same crypto speed: the
// file layer's crates are opt-level 3 either way).
const fast = [
  '--config',
  'profile.release.lto=false',
  '--config',
  'profile.release.codegen-units=16',
];

function writeFile(path: string, bytes: number) {
  const fd = openSync(path, 'w');
  try {
    for (let left = bytes; left > 0; left -= 8 * MIB)
      writeSync(fd, randomBytes(Math.min(8 * MIB, left)));
  } finally {
    closeSync(fd);
  }
}

const sha = (path: string) =>
  new Promise<string>((done, fail) => {
    const h = createHash('sha256');
    createReadStream(path)
      .on('data', (d) => h.update(d))
      .on('end', () => done(h.digest('hex')))
      .on('error', fail);
  });

let dir = '';
let server: ChildProcess | undefined;
let out = '';

test.beforeAll(() => {
  test.setTimeout(900_000);
  const free = statfsSync(tmpdir());
  if (free.bavail * free.bsize < 15 * 1024 ** 3 + 3 * SIZE)
    throw new Error('Less than 15 GB would be left free: not running.');
  execFileSync('npm', ['run', 'build:tauri', '-w', '@bloop/web'], {
    cwd: root,
    stdio: 'ignore',
    shell: true,
  });
  execFileSync(
    'cargo',
    ['build', '--release', '--example', 'boost_serve', '--manifest-path', manifest, ...fast],
    { cwd: root, stdio: 'ignore' },
  );
  if (!existsSync(join(root, 'web/dist/boost.html')))
    throw new Error('web/dist/boost.html is missing');
  exe = runner();
  dir = mkdtempSync(join(tmpdir(), 'bloop-boost-bench-'));
});

test.afterAll(() => {
  server?.stdin?.end();
  server?.kill();
  if (dir) rmSync(dir, { recursive: true, force: true });
});

async function startServer(offer: string, save: string): Promise<string> {
  server?.stdin?.end();
  server?.kill();
  out = '';
  server = spawn(exe, [join(root, 'web/dist'), save, offer], {
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  server.stdout!.on('data', (d: Buffer) => (out += d.toString()));
  await expect.poll(() => out, { timeout: 30_000 }).toContain('LINK ');
  return /LINK (\S+)/.exec(out)![1]!;
}

for (const [name, engine] of [
  ['chromium', chromium],
  ['webkit', webkit],
] as [string, BrowserType][]) {
  test(`LAN Boost, ${name}: ${SIZE / MIB} MiB up and down`, async () => {
    test.setTimeout(240_000);
    const up = join(dir, `${name}-up.bin`);
    const down = join(dir, `${name}-down.bin`);
    const save = join(dir, `${name}-saved`);
    mkdirSync(save);
    writeFile(up, SIZE);
    writeFile(down, SIZE);
    const link = await startServer(down, save);
    const browser = await engine.launch();
    try {
      const page = await (await browser.newContext({ acceptDownloads: true })).newPage();
      // A plain http:// page on another device has no crypto.subtle; loopback would.
      await page.addInitScript(() =>
        Object.defineProperty(globalThis.crypto, 'subtle', { get: () => undefined }),
      );
      await page.goto(link);
      await expect(page.locator('#status')).toHaveText('Connected to the computer.');
      expect(await page.evaluate(() => globalThis.crypto.subtle)).toBeUndefined();

      await page.setInputFiles('#files', up);
      const sent = page.locator('#sent li').first();
      await expect(sent).toHaveText(/^(Sent|Not sent)/, { timeout: 600_000 });
      expect(await sent.textContent()).toMatch(/^Sent /);
      await expect.poll(() => out, { timeout: 30_000 }).toContain('RECEIVED ');
      const saved = /RECEIVED (.+)/.exec(out)![1]!.trim();
      expect(await sha(saved)).toBe(await sha(up));
      console.log(
        `boost up    ${name.padEnd(8)} ${SIZE / MIB} MiB  ${/([\d.]+) MB\/s/.exec((await sent.textContent())!)![1]} MB/s (page to computer, loopback, no crypto.subtle)`,
      );

      await page.getByRole('button', { name: 'Download' }).click();
      const got = page.locator('#offer li').nth(1);
      await expect(got.locator('.save').or(page.locator('#offer li.bad'))).toBeVisible({
        timeout: 600_000,
      });
      expect(await page.locator('#offer li.bad').allTextContents()).toEqual([]);
      const speed = /([\d.]+) MB\/s/.exec((await got.textContent())!)![1];
      const [file] = await Promise.all([
        page.waitForEvent('download'),
        got.locator('.save').click(),
      ]);
      const fetched = join(dir, `${name}-fetched.bin`);
      await file.saveAs(fetched);
      expect(await sha(fetched)).toBe(await sha(down));
      console.log(
        `boost down  ${name.padEnd(8)} ${SIZE / MIB} MiB  ${speed} MB/s (computer to page, loopback, no crypto.subtle)`,
      );
    } finally {
      await browser.close();
    }
  });
}
