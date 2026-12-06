// Renders public/icon.svg to the PNG sizes iOS and the PWA manifest need. Run: node e2e/icons.mjs
import { chromium } from '@playwright/test';
import { readFileSync } from 'node:fs';
const svg = readFileSync(new URL('../web/public/icon.svg', import.meta.url), 'utf8');
const browser = await chromium.launch();
for (const size of [192, 512]) {
  const page = await browser.newPage({ viewport: { width: size, height: size } });
  await page.setContent(
    `<style>*{margin:0}svg{width:${size}px;height:${size}px;display:block}</style>${svg}`,
  );
  await page.screenshot({
    path: new URL(`../web/public/icon-${size}.png`, import.meta.url).pathname.replace(
      /^\/(\w:)/,
      '$1',
    ),
  });
  await page.close();
}
await browser.close();
