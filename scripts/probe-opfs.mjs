// Tries to write 2.2 GB into OPFS in (a) an ephemeral context and (b) a persistent profile, to see which one hits the quota.
import { chromium } from '@playwright/test';
import http from 'node:http';
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

// BRAVE_PATH=<brave.exe> probes Brave instead of Edge.
// `node scripts/probe-opfs.mjs brave` finds Brave in the standard install folders.
const bravePath = [process.env.BRAVE_PATH, `${process.env.ProgramFiles}/BraveSoftware/Brave-Browser/Application/brave.exe`, `${process.env.LOCALAPPDATA}/BraveSoftware/Brave-Browser/Application/brave.exe`].find((p) => p && existsSync(p));
const LAUNCH = process.argv[2] === 'brave' ? { executablePath: bravePath } : { channel: 'msedge' };
const srv =http.createServer((_, r) => r.end('<p>q')).listen(0);
const url = `http://localhost:${srv.address().port}/`;

async function tryWrite(page) {
  return page.evaluate(async () => {
    const src = `onmessage = async () => {
      try {
        const d = await navigator.storage.getDirectory();
        const h = await (await d.getFileHandle('probe', { create: true })).createSyncAccessHandle();
        const buf = new Uint8Array(1 << 20);
        for (let i = 0; i < 2200; i++) h.write(buf, { at: i * buf.length });
        h.close(); await d.removeEntry('probe');
        postMessage('ok');
      } catch (e) { postMessage(e.name + ': ' + e.message); }
    }`;
    const w = new Worker(URL.createObjectURL(new Blob([src])));
    return new Promise((res) => { w.onmessage = (e) => res(e.data); w.postMessage(0); });
  });
}

const b = await chromium.launch(LAUNCH);
console.log('ephemeral:', await tryWrite(await (await b.newContext()).newPage().then(async (p) => (await p.goto(url), p))));
await b.close();

const ctx = await chromium.launchPersistentContext(mkdtempSync(join(tmpdir(), 'probe-')), LAUNCH);
const p = await ctx.newPage();
await p.goto(url);
console.log('persistent:', await tryWrite(p));
await ctx.close();
srv.close();
