// `npm run bench`: how fast a file goes from Edge to Brave on this PC, directly and through the relay.
// BENCH_MB sets the size (default 200).
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { bigFile, freeGB, makeTempDir } from '../fixtures.ts';
import { person, removeDir, startDev, type DevServer, type Person } from '../human/harness.ts';
import { describeMeasure, timedSend } from '../human/measure.ts';
import * as ui from '../human/steps.ts';

const SIZE = Number(process.env.BENCH_MB ?? 200) * 1024 * 1024;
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
  ['direct', /^Direct/, undefined],
  ['relay', 'Encrypted relay', NO_UDP],
] as const) {
  test(route, async () => {
    const sender = await person('edge', 'Eli');
    people.push(sender);
    const receiver = await person('brave', 'Bea', preferences);
    people.push(receiver);
    await ui.joinByLink(receiver, await ui.createRoom(sender, server.url));
    await ui.allow(sender);
    await ui.connectedCount(receiver, 2);
    await expect(ui.route(sender)).toHaveText(label, { timeout: 15_000 });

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
}
