// `npm run bench`: how fast a file goes from Edge to Brave on this PC, directly and through the relay.
// BENCH_MB sets the size (default 200). Then the same for a batch of small files picked at once.
import { randomBytes } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { bigFile, freeGB, makeTempDir } from '../fixtures.ts';
import { person, removeDir, startDev, type DevServer, type Person } from '../human/harness.ts';
import { cpuByType, cpuLine, describeMeasure, pickFile, since, timedSend } from '../human/measure.ts';
import * as ui from '../human/steps.ts';

const SIZE = Number(process.env.BENCH_MB ?? 200) * 1024 * 1024;
const SMALL = { count: 100, bytes: 100 * 1024 };
/** The browser setting that leaves only the relay (also used by e2e/human/failures.spec.ts). */
const NO_UDP = { webrtc: { ip_handling_policy: 'disable_non_proxied_udp' } };

let server: DevServer;
let files: string;
const people: Person[] = [];

test.beforeAll(async () => {
  // The file, and the copy the receiving browser stores.
  test.skip(freeGB() - (3 * SIZE) / 1024 ** 3 < 15, 'not enough free disk space');
  files = makeTempDir();
  await bigFile(join(files, 'bench.bin'), SIZE);
  for (let i = 0; i < SMALL.count; i++)
    writeFileSync(join(files, `small-${i}.bin`), randomBytes(SMALL.bytes));
  server = await startDev('dev');
});
test.afterAll(() => {
  server?.stop();
  if (files) removeDir(files);
});
test.afterEach(async () => {
  await Promise.all(people.splice(0).map((p) => p.close()));
});

for (const [route, label, preferences] of [
  ['direct', /^(Nearby|Direct)$/, undefined],
  ['relay', /^(Relay|Slow route)$/, NO_UDP],
] as const) {
  /** Edge and Brave in one room, on the route being measured. */
  async function pair() {
    const sender = await person('edge', 'Eli');
    people.push(sender);
    const receiver = await person('brave', 'Bea', preferences);
    people.push(receiver);
    await ui.joinByLink(receiver, await ui.createRoom(sender, server.url));
    await ui.allow(sender);
    await ui.connectedCount(receiver, 2);
    await expect(ui.route(sender)).toHaveText(label, { timeout: 15_000 });
    return { sender, receiver };
  }

  test(route, async () => {
    const { sender, receiver } = await pair();
    const m = await timedSend(
      sender,
      receiver,
      join(files, 'bench.bin'),
      'bench.bin',
      SIZE,
      600_000,
    );
    console.log(describeMeasure(`${route}, ${SIZE / 1024 / 1024} MB`, m));
  });

  test(`${route}, small files`, async () => {
    const { sender, receiver } = await pair();
    await ui.showTab(receiver, 'Files');
    const paths = Array.from({ length: SMALL.count }, (_, i) => join(files, `small-${i}.bin`));
    const cpu = { sender: await cpuByType(sender), receiver: await cpuByType(receiver) };
    const picked = Date.now();
    await pickFile(sender, ...paths);
    // "Ask first" is on, so each offer waits for Accept; accept them as they arrive.
    // Clicked inside the page, so the test's own round trips don't count against the app.
    await expect(async () => {
      await receiver.page.evaluate(() =>
        document.querySelectorAll<HTMLElement>('[data-testid="accept-file"]').forEach((b) => b.click()),
      );
      expect(await receiver.page.getByTestId('save').count()).toBe(SMALL.count);
    }).toPass({ timeout: 120_000, intervals: [25] });
    const seconds = (Date.now() - picked) / 1000;
    console.log(
      `${route}, ${SMALL.count} files of ${SMALL.bytes / 1024} KB: ${seconds.toFixed(1)} s (${(SMALL.count / seconds).toFixed(1)} files/s)\n  CPU, sender: ${cpuLine(since(await cpuByType(sender), cpu.sender))}\n  CPU, receiver: ${cpuLine(since(await cpuByType(receiver), cpu.receiver))}`,
    );
  });
}
