// "Unlimited files": 2 GB from Edge to Brave arrives whole, and neither page piles it up in memory.
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { bigFile, freeGB, makeTempDir } from '../fixtures.ts';
import { person, removeDir, startDev, type DevServer, type Person } from './harness.ts';
import { describeMeasure, timedSend } from './measure.ts';
import * as ui from './steps.ts';

const SIZE = 2 * 1024 ** 3;
/** The budget in OVERNIGHT.md, for the page's own process (an idle browser alone is already past it). */
const MAX_PAGE_MB = 500;

let server: DevServer | undefined;
let files: string | undefined;
const people: Person[] = [];

test.afterEach(async () => {
  await Promise.all(people.splice(0).map((p) => p.close()));
  server?.stop();
  if (files) removeDir(files);
});

test('2 GB arrives whole, with memory staying flat', async () => {
  test.skip(freeGB() < 30, 'needs 30 GB free');
  test.setTimeout(20 * 60_000);
  files = makeTempDir();
  await bigFile(join(files, 'two-gigabytes.bin'), SIZE);
  server = await startDev('dev');
  const sender = await person('edge', 'Eli');
  people.push(sender);
  const receiver = await person('brave', 'Bea');
  people.push(receiver);
  await ui.joinByLink(receiver, await ui.createRoom(sender, server.url));
  await ui.allow(sender);
  await ui.connectedCount(receiver, 2);
  await expect(ui.route(sender)).toHaveText(/^(Nearby|Direct)$/, { timeout: 15_000 });

  const m = await timedSend(
    sender,
    receiver,
    join(files, 'two-gigabytes.bin'),
    'two-gigabytes.bin',
    SIZE,
    15 * 60_000,
  );
  console.log(describeMeasure('direct, 2 GB', m));
  expect(m.peakMb.sender.page).toBeLessThan(MAX_PAGE_MB);
  expect(m.peakMb.receiver.page).toBeLessThan(MAX_PAGE_MB);
});
