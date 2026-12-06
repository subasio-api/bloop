// Prints the storage quota a fresh Playwright browser context reports (Edge, then bundled chromium).
import { chromium } from '@playwright/test';
import http from 'node:http';

const srv = http.createServer((_, r) => r.end('<p>q')).listen(0);
const url = `http://localhost:${srv.address().port}/`;
for (const channel of ['msedge', undefined]) {
  const b = await chromium.launch(channel ? { channel } : {}).catch(() => null);
  if (!b) continue;
  const p = await (await b.newContext()).newPage();
  await p.goto(url);
  const e = await p.evaluate(() => navigator.storage.estimate());
  console.log(channel ?? 'chromium', `quota ${(e.quota / 1024 ** 3).toFixed(2)} GB, usage ${e.usage}`);
  await b.close();
}
srv.close();
