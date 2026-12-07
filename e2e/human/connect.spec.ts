import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { makeTempDir, pdfBytes } from '../fixtures.ts';
import {
  browserPath,
  person,
  removeDir,
  startDev,
  type BrowserName,
  type DevServer,
  type Person,
} from './harness.ts';
import * as ui from './steps.ts';

const MB = 1024 * 1024;

// Brave and Edge are the owner's two browsers; Chrome joins in as the host when it is installed.
const PAIRS: [BrowserName, BrowserName][] = [
  ['brave', 'edge'],
  ['edge', 'brave'],
  ...(browserPath('chrome') ? [['chrome', 'edge'] as [BrowserName, BrowserName]] : []),
];

for (const script of ['dev', 'dev:phone'] as const) {
  test.describe(`npm run ${script}`, () => {
    let server: DevServer;
    let files: string;
    const people: Person[] = [];

    test.beforeAll(async () => {
      files = makeTempDir();
      server = await startDev(script);
    });
    test.afterAll(() => {
      server?.stop();
      removeDir(files);
    });
    test.afterEach(async () => {
      const info = test.info();
      if (info.status !== info.expectedStatus) {
        for (const p of people) await attachReport(p, info);
        await info.attach('dev-server.log', { body: server.log(), contentType: 'text/plain' });
      }
      await Promise.all(people.splice(0).map((p) => p.close()));
    });

    for (const [hostBrowser, guestBrowser] of PAIRS) {
      test(`${hostBrowser} makes a room, ${guestBrowser} joins by link, files and chat go both ways`, async () => {
        const host = await person(hostBrowser, 'Hana');
        people.push(host);
        const guest = await person(guestBrowser, 'Gil');
        people.push(guest);

        await ui.joinByLink(guest, await ui.createRoom(host, server.url));
        await expect(host.page.getByTestId('join-request')).toBeVisible({ timeout: 3000 });
        await ui.allow(host);
        // Connected (over the relay) within 3 s, and moved to a direct path within 15 s.
        for (const p of [host, guest])
          await expect(p.page.getByTestId('status')).toContainText('2 connected', { timeout: 3000 });
        for (const p of [host, guest]) {
          await ui.showTab(p, 'Room');
          await expect(ui.route(p)).toHaveText(/^Direct/, { timeout: 15_000 });
        }

        for (const [from, to] of [
          [host, guest],
          [guest, host],
        ]) {
          const name = `from-${from.name}.pdf`;
          writeFileSync(join(files, name), pdfBytes(20 * MB));
          await ui.sendFile(from, to, join(files, name), name);
          await ui.chat(from, to, `hello from ${from.name}`);
        }
        // Which path was used, so the run's output shows it.
        const report = await host.page.evaluate(() =>
          (window as unknown as { __bloop: { report(): string } }).__bloop.report(),
        );
        console.log(report.match(/selected pair: .*/)?.[0]);
      });
    }
  });
}

/** What was on screen, what the console said, and the app's own connection report. */
async function attachReport(p: Person, info: ReturnType<typeof test.info>) {
  const body = [
    `url: ${p.page.url()}`,
    '--- screen ---',
    await p.page
      .locator('body')
      .innerText({ timeout: 5000 })
      .catch((e) => String(e)),
    '--- console ---',
    ...p.console,
    '--- connection report ---',
    await p.page
      .evaluate(() =>
        (window as unknown as { __bloop?: { report(): string } }).__bloop?.report(),
      )
      .catch((e) => String(e)),
  ].join('\n');
  writeFileSync(info.outputPath(`${p.name}.txt`), body);
  await p.page.screenshot({ path: info.outputPath(`${p.name}.png`) }).catch(() => {});
}
