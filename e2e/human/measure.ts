// What a transfer costs: time, and each browser's processor time and memory.
import { execFile } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { promisify } from 'node:util';
import { expect } from '@playwright/test';
import type { Person } from './harness.ts';
import * as ui from './steps.ts';

const run = promisify(execFile);
const MB = 1024 * 1024;

interface Proc {
  type: string;
  id: number;
  cpuTime: number;
}

/** The browser's own list of its processes. */
async function processes(p: Person): Promise<Proc[]> {
  const session = await p.context.browser()!.newBrowserCDPSession();
  const { processInfo } = await session.send('SystemInfo.getProcessInfo');
  await session.detach();
  return processInfo;
}

/** Processor seconds so far, by kind of process (renderer = the page and its workers). */
async function cpuByType(p: Person): Promise<Record<string, number>> {
  const out: Record<string, number> = {};
  for (const x of await processes(p)) out[x.type] = (out[x.type] ?? 0) + x.cpuTime;
  return out;
}

const since = (now: Record<string, number>, then: Record<string, number>) =>
  Object.fromEntries(Object.entries(now).map(([type, s]) => [type, s - (then[type] ?? 0)]));

/** Private memory of each process id, in MB. */
async function privateMb(ids: number[]): Promise<Map<number, number>> {
  const out = new Map<number, number>();
  if (process.platform !== 'win32') {
    for (const id of ids) {
      try {
        const kb = /RssAnon:\s+(\d+)/.exec(readFileSync(`/proc/${id}/status`, 'utf8'))?.[1];
        if (kb) out.set(id, Number(kb) / 1024);
      } catch {
        /* it has exited */
      }
    }
    return out;
  }
  const script = `Get-Process -Id ${ids.join(',')} -ErrorAction SilentlyContinue | ForEach-Object { "$($_.Id) $($_.PrivateMemorySize64)" }; exit 0`;
  const { stdout } = await run('powershell', ['-NoProfile', '-Command', script]);
  for (const line of stdout.trim().split(/\r?\n/)) {
    const [id, bytes] = line.split(' ').map(Number);
    if (id) out.set(id, bytes / MB);
  }
  return out;
}

/** The highest memory seen while watching: the biggest page process, and the whole browser. */
function watchMemory(p: Person) {
  const peak = { page: 0, browser: 0 };
  let stopped = false;
  const loop = (async () => {
    while (!stopped) {
      // A browser that has closed has no processes left to look at.
      const list = await processes(p).catch(() => []);
      if (!list.length) return;
      const mb = await privateMb(list.map((x) => x.id));
      const pages = list.filter((x) => x.type === 'renderer').map((x) => mb.get(x.id) ?? 0);
      peak.page = Math.max(peak.page, ...pages);
      peak.browser = Math.max(
        peak.browser,
        [...mb.values()].reduce((a, b) => a + b, 0),
      );
      await new Promise((r) => setTimeout(r, 500));
    }
  })();
  return async () => {
    stopped = true;
    await loop;
    return peak;
  };
}

/**
 * What choosing a file in the picker does. Playwright's own setInputFiles refuses files over 50 MB for a
 * browser it only attached to.
 */
export async function pickFile(p: Person, ...paths: string[]) {
  const session = await p.context.newCDPSession(p.page);
  const { root } = await session.send('DOM.getDocument');
  const { nodeId } = await session.send('DOM.querySelector', {
    nodeId: root.nodeId,
    selector: '[data-testid="file-input"]',
  });
  await session.send('DOM.setFileInputFiles', { files: paths, nodeId });
  await session.detach();
}

export interface Measure {
  mbPerSecond: number;
  /** Reading and hashing the file before it can be offered. */
  prepareSeconds: number;
  transferSeconds: number;
  cpuSeconds: { sender: Record<string, number>; receiver: Record<string, number> };
  peakMb: {
    sender: { page: number; browser: number };
    receiver: { page: number; browser: number };
  };
}

/** Sends one file through the UI and times it from the offer arriving until the receiver has checked its hash. */
export async function timedSend(
  from: Person,
  to: Person,
  path: string,
  name: string,
  bytes: number,
  timeout: number,
): Promise<Measure> {
  await ui.showTab(from, 'Room');
  await ui.showTab(to, 'Files');
  const stop = { sender: watchMemory(from), receiver: watchMemory(to) };
  const cpu = { sender: await cpuByType(from), receiver: await cpuByType(to) };
  const picked = Date.now();
  await pickFile(from, path);
  const card = to.page.getByTestId('inbox-file').filter({ hasText: name });
  await expect(card).toBeVisible({ timeout });
  const started = Date.now();
  const prepareSeconds = (started - picked) / 1000;
  // With "ask first" on, the bytes wait for Accept.
  const accept = card.getByTestId('accept-file');
  if (await accept.isVisible()) await accept.click();
  await expect(card.getByTestId('save')).toBeVisible({ timeout });
  const transferSeconds = (Date.now() - started) / 1000;
  return {
    mbPerSecond: bytes / MB / transferSeconds,
    prepareSeconds,
    transferSeconds,
    cpuSeconds: {
      sender: since(await cpuByType(from), cpu.sender),
      receiver: since(await cpuByType(to), cpu.receiver),
    },
    peakMb: { sender: await stop.sender(), receiver: await stop.receiver() },
  };
}

function cpuLine(types: Record<string, number>): string {
  const total = Object.values(types).reduce((a, b) => a + b, 0);
  const parts = Object.entries(types)
    .filter(([, s]) => s >= 0.5)
    .map(([type, s]) => `${type} ${s.toFixed(1)}`);
  return `${total.toFixed(1)} s (${parts.join(', ')})`;
}

export function describeMeasure(what: string, m: Measure): string {
  const mem = (x: { page: number; browser: number }) =>
    `page ${x.page.toFixed(0)} MB, whole browser ${x.browser.toFixed(0)} MB`;
  return [
    `${what}: ${m.mbPerSecond.toFixed(1)} MB/s (${m.transferSeconds.toFixed(1)} s, after ${m.prepareSeconds.toFixed(1)} s to prepare)`,
    `  CPU, sender: ${cpuLine(m.cpuSeconds.sender)}`,
    `  CPU, receiver: ${cpuLine(m.cpuSeconds.receiver)}`,
    `  peak memory, sender: ${mem(m.peakMb.sender)}`,
    `  peak memory, receiver: ${mem(m.peakMb.receiver)}`,
  ].join('\n');
}
