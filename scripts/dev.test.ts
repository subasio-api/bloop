import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import net from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
// @ts-expect-error plain .mjs script, no types
import { cleanTemp } from './clean-temp.mjs';
// @ts-expect-error plain .mjs script, no types
import { offerToStopOld } from './dev.mjs';
// @ts-expect-error plain .mjs script, no types
import { freePort, isBusy } from './ports.mjs';
// @ts-expect-error plain .mjs script, no types
import { devProcesses, onProfile, testBrowsers } from './procs.mjs';

const listen = (port = 0) =>
  new Promise<net.Server>((resolve) => {
    const s = net.createServer().listen(port, '127.0.0.1', () => resolve(s));
  });

describe('dev port detection', () => {
  it('sees a busy port and skips to the next free one', async () => {
    const a = await listen();
    const port = (a.address() as net.AddressInfo).port;
    expect(await isBusy(port)).toBe(true);
    const next = await freePort(port);
    expect(next).toBeGreaterThan(port);
    expect(await isBusy(next)).toBe(false);
    a.close();
  });

  it('fails loudly when nothing is free in range', async () => {
    const a = await listen();
    const port = (a.address() as net.AddressInfo).port;
    await expect(freePort(port, 1)).rejects.toThrow(/No free port/);
    a.close();
  });
});

describe('finding bloop’s dev servers', () => {
  const p = (pid: number, ppid: number, command: string) => ({ pid, ppid, command });
  const found = (list: ReturnType<typeof p>[], self = 1) =>
    (devProcesses(list, 'C:\\Dev\\Beam', self) as ReturnType<typeof p>[]).map((x) => x.pid);

  it('finds Vite, wrangler, the Worker runtime and what they started', () => {
    expect(
      found([
        p(10, 2, '"node" "C:\\Dev\\Beam\\node_modules\\.bin\\\\..\\vite\\bin\\vite.js" --host'),
        p(11, 10, 'C:\\somewhere\\esbuild.exe --service'),
        p(12, 2, 'node C:/dev/beam/node_modules/wrangler/wrangler-dist/cli.js dev'),
        p(13, 99, 'C:\\Dev\\Beam\\node_modules\\@cloudflare\\workerd-windows-64\\bin\\workerd.exe'),
      ]),
    ).toEqual([10, 11, 12, 13]);
  });

  it('finds the tests’ local Nostr relay', () => {
    expect(
      found([
        p(20, 2, 'node e2e/signalServers.ts 7447'),
        p(21, 2, '"C:\\Program Files\\nodejs\\node.exe" e2e/signalServers.ts 7447'),
        p(22, 2, 'node other/signalServers.ts'),
      ]),
    ).toEqual([20, 21]);
  });

  it('finds the tests’ local iroh relay, and not another project’s', () => {
    expect(
      found([
        p(40, 2, 'cargo run --quiet --example test_relay --manifest-path net/Cargo.toml -- 7449'),
        p(41, 40, 'C:\\Dev\\Beam\\net\\target\\debug\\examples\\test_relay.exe 7449'),
        p(42, 2, '"C:\\Dev\\Beam\\net\\target\\debug\\examples\\test_relay.exe" 7449'),
        p(43, 2, 'C:\\Dev\\Other\\net\\target\\debug\\examples\\test_relay.exe 7449'),
        p(44, 2, 'cargo run --example test_relay --manifest-path other/Cargo.toml'),
      ]),
    ).toEqual([40, 41, 42]);
  });

  it('leaves other projects, other tools and itself alone', () => {
    expect(
      found(
        [
          p(20, 2, 'node C:\\Dev\\Other\\node_modules\\vite\\bin\\vite.js'),
          p(21, 2, 'node C:\\Dev\\Beam-old\\node_modules\\vite\\bin\\vite.js'),
          p(22, 2, 'node C:\\Dev\\Beam\\node_modules\\vitest\\vitest.mjs run'),
          p(23, 2, 'node C:\\Dev\\Beam\\node_modules\\@playwright\\test\\cli.js test'),
          // Whoever is asking, and whatever started it.
          p(30, 2, 'node C:\\Dev\\Beam\\node_modules\\wrangler\\bin\\wrangler.js'),
          p(31, 30, 'node scripts/stop.mjs'),
        ],
        31,
      ),
    ).toEqual([]);
  });
});

describe('finding test browsers left running', () => {
  const p = (pid: number, command: string) => ({ pid, ppid: 1, command });
  it('finds Edge, Brave and Chrome on bloop-* profiles and nothing else', () => {
    const temp = 'C:\\Users\\a\\AppData\\Local\\Temp';
    const list = [
      p(1, `C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe --user-data-dir=${temp}\\bloop-human-edge-Ab12 --remote-debugging-port=0`),
      p(2, `"C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe" --type=renderer --user-data-dir="${temp}\\bloop-human-brave-x9" --lang=en`),
      p(3, `/usr/bin/google-chrome --user-data-dir=/tmp/bloop-bench-chrome-1`),
      // A person's own browsers and other tools.
      p(4, `"C:\\Program Files\\BraveSoftware\\Brave-Browser\\Application\\brave.exe" --type=renderer`),
      p(5, `msedge.exe --user-data-dir=${temp}\\playwright_chromiumdev_profile-1`),
      p(6, `node C:\\Dev\\Beam\\scripts\\x.mjs --user-data-dir=${temp}\\bloop-human-edge-Ab12`),
      p(7, `msedge.exe --user-data-dir=${temp}\\bloop-human-edge-Ab12\\..\\mine`),
    ];
    expect((testBrowsers(list) as { pid: number }[]).map((x) => x.pid)).toEqual([1, 2, 3]);
  });

  it('finds every process on one profile folder, and not on a longer name', () => {
    const dir = 'E:\\Tmp\\bloop-human-edge-Ab12';
    const list = [
      p(1, `msedge.exe --user-data-dir=${dir} --remote-debugging-port=0`),
      p(2, `"msedge.exe" --type=gpu-process --user-data-dir="e:/tmp/bloop-human-edge-Ab12" --x`),
      p(3, `msedge.exe --user-data-dir=${dir}x --remote-debugging-port=0`),
      p(4, `msedge.exe --user-data-dir=E:\\Tmp\\bloop-human-edge-Zz99`),
    ];
    expect((onProfile(list, dir) as { pid: number }[]).map((x) => x.pid)).toEqual([1, 2]);
  });
});

describe('an older dev server', () => {
  async function run(running: number[], answer?: string) {
    const killed: number[] = [];
    const said: string[] = [];
    await offerToStopOld({
      find: () => running.map((pid) => ({ pid })),
      ask: answer === undefined ? undefined : async () => answer,
      kill: (pid: number) => killed.push(pid),
      log: (line: string) => said.push(line),
    });
    return { killed, said: said.join('\n') };
  }

  it('is stopped on Enter or yes, and kept on no', async () => {
    expect((await run([7, 8], '')).killed).toEqual([7, 8]);
    expect((await run([7], 'y')).killed).toEqual([7]);
    expect((await run([7], 'No')).killed).toEqual([]);
  });

  it('is only warned about when nobody can answer', async () => {
    const { killed, said } = await run([7]);
    expect(killed).toEqual([]);
    expect(said).toContain('npm run stop');
  });

  it('is not mentioned when there is none', async () => {
    expect((await run([], 'y')).said).toBe('');
  });
});

describe('clean:temp', () => {
  it('removes bloop’s folders and nothing else', () => {
    const dir = mkdtempSync(join(tmpdir(), 'bloop-clean-test-'));
    try {
      for (const name of ['bloop-ask-1', 'bloop-e2e-2', 'someone-else']) {
        mkdirSync(join(dir, name));
        writeFileSync(join(dir, name, 'file'), 'x');
      }
      expect(cleanTemp(dir)).toEqual({ removed: 2, kept: [] });
      expect(existsSync(join(dir, 'bloop-ask-1'))).toBe(false);
      expect(existsSync(join(dir, 'someone-else', 'file'))).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});
