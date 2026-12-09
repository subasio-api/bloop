// The owner's two screenshots (found in P1, fixed in P2): a browser that can't make a direct link
// still gets asked in, and talks through the encrypted relay.
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from '@playwright/test';
import { makeTempDir, pdfBytes } from '../fixtures.ts';
import { person, removeDir, startDev, type DevServer, type Person } from './harness.ts';
import * as ui from './steps.ts';

/** A common privacy setting (also set by VPNs and extensions): WebRTC may not use plain UDP. */
const NO_UDP = { webrtc: { ip_handling_policy: 'disable_non_proxied_udp' } };

let server: DevServer;
let files: string;
const people: Person[] = [];
test.beforeAll(async () => {
  files = makeTempDir();
  server = await startDev('dev');
});
test.afterAll(() => {
  server?.stop();
  removeDir(files);
});
test.afterEach(async () => {
  const info = test.info();
  if (info.status !== info.expectedStatus) {
    for (const p of people) await ui.attachReport(p, info);
    await info.attach('dev-server.log', { body: server.log(), contentType: 'text/plain' });
  }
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

test('a browser without UDP is asked in, and files go through the relay', async () => {
  const { host, guest } = await pair(NO_UDP);
  await expect(host.page.getByTestId('join-request')).toBeVisible({ timeout: 3000 });
  await ui.allow(host);
  await ui.connectedCount(host, 2);
  await ui.connectedCount(guest, 2);

  for (const [from, to] of [
    [host, guest],
    [guest, host],
  ]) {
    const name = `relay-from-${from.name}.pdf`;
    writeFileSync(join(files, name), pdfBytes(20 * 1024 * 1024));
    await ui.sendFile(from, to, join(files, name), name);
    await ui.chat(from, to, `through the relay from ${from.name}`);
  }
  // Long past the old 20 s "Can't reach this device".
  await host.page.waitForTimeout(22_000);
  for (const p of [host, guest]) {
    await ui.connectedCount(p, 2);
    await ui.showTab(p, 'Room');
    await expect(ui.route(p)).toHaveText(/^(Relay|Slow route)$/);
    await expect(p.page.getByText(/Can’t reach/)).toHaveCount(0);
  }
});

test('a host who closed the window can come back and still be in charge', async () => {
  const { host, guest, link } = await pair();
  await ui.allow(host);
  await ui.connectedCount(guest, 2);

  // The window is closed and the link opened again.
  const again = await host.context.newPage();
  again.on('console', (m) => host.console.push(`${m.type()}: ${m.text()}`));
  await host.page.close();
  host.page = again;
  await ui.visit(host, link);

  await ui.connectedCount(host, 2);
  await ui.connectedCount(guest, 2);
  await expect(host.page.getByRole('button', { name: 'Lock room' })).toBeVisible();
});
