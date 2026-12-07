// The owner's two screenshots, reproduced. Each test describes what SHOULD happen and is marked
// `test.fail()` while the bug is there: it turns red as soon as the bug is fixed, so remove the mark then.
import { writeFileSync } from 'node:fs';
import { expect, test } from '@playwright/test';
import { person, startDev, type DevServer, type Person } from './harness.ts';
import * as ui from './steps.ts';

/** A common privacy setting (also set by VPNs and extensions): WebRTC may not use plain UDP. */
const NO_UDP = { webrtc: { ip_handling_policy: 'disable_non_proxied_udp' } };

let server: DevServer;
const people: Person[] = [];
test.beforeAll(async () => {
  server = await startDev('dev');
});
test.afterAll(() => server?.stop());
test.afterEach(async () => {
  await Promise.all(people.splice(0).map((p) => p.close()));
});

async function pair(guestPreferences?: object) {
  const host = await person('brave', 'Hana');
  people.push(host);
  const guest = await person('edge', 'Gil', guestPreferences);
  people.push(guest);
  const link = await ui.createRoom(host, server.url);
  await ui.joinByLink(guest, link);
  return { host, guest, link };
}

/** What each person sees, and the app's own connection report, saved with the test results. */
async function evidence(label: string) {
  for (const p of people) {
    const screen = await p.page.locator('body').innerText();
    const report = await p.page.evaluate(() =>
      (window as unknown as { __bloop: { report(): string } }).__bloop.report(),
    );
    writeFileSync(test.info().outputPath(`${label}-${p.name}.txt`), `${screen}\n\n${report}\n`);
  }
}

test('a browser without UDP still reaches the host, who can let it in', async () => {
  test.fail(true, 'known bug until P2');
  const { host, guest } = await pair(NO_UDP);

  // Screenshot 1: "1 connected", "To: nobody here yet" on both sides, and no Allow / Deny.
  await host.page.waitForTimeout(5000);
  await evidence('at-5s');
  for (const p of [host, guest]) {
    await expect(p.page.getByTestId('status')).toContainText('1 connected');
    await expect(p.page.getByTestId('recipients')).toContainText('nobody here yet');
  }
  // Screenshot 2: after 20 s, "Can't reach this device", and the relay never takes over.
  await host.page.waitForTimeout(20_000);
  await evidence('at-25s');
  await expect(guest.page.getByText('Can’t reach this device')).toBeVisible();

  await expect(host.page.getByTestId('join-request')).toBeVisible();
  await ui.allow(host);
  await ui.connectedCount(guest, 2);
});

test('a host who closed the window can come back and still be in charge', async () => {
  test.fail(true, 'known bug until P2');
  const { host, guest, link } = await pair();
  await ui.allow(host);
  await ui.connectedCount(guest, 2);

  // The window is closed and the link opened again (a reload keeps the host's token; this doesn't).
  const again = await host.context.newPage();
  await host.page.close();
  host.page = again;
  await ui.visit(host, link);

  await host.page.waitForTimeout(8000);
  await evidence('reopened');
  await ui.connectedCount(host, 2);
});
