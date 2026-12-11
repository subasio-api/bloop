// Joining, as two people see it: the wait, the question, and the answer.
import { expect, test } from '@playwright/test';
import { person, startDev, type DevServer, type Person } from './harness.ts';
import * as ui from './steps.ts';

let server: DevServer;
const people: Person[] = [];
test.beforeAll(async () => {
  server = await startDev('dev');
});
test.afterAll(() => server?.stop());
test.afterEach(async () => {
  const info = test.info();
  if (info.status !== info.expectedStatus) {
    for (const p of people) await ui.attachReport(p, info);
    await info.attach('dev-server.log', { body: server.log(), contentType: 'text/plain' });
  }
  await Promise.all(people.splice(0).map((p) => p.close()));
});

async function knock() {
  const host = await person('brave', 'Hana');
  people.push(host);
  const guest = await person('edge', 'Gil');
  people.push(guest);
  await ui.joinByLink(guest, await ui.createRoom(host, server.url));
  const question = host.page.getByTestId('join-request');
  await expect(question).toContainText('Gil', { timeout: 3000 });
  await expect(guest.page.getByTestId('waiting')).toContainText('Waiting for Hana to let you in');
  await expect(host.page.getByTestId('status')).toContainText('1 waiting at the door');
  await ui.connectedCount(host, 1);
  await ui.connectedCount(guest, 1);
  return { host, guest, question };
}

test('Deny turns the newcomer away', async () => {
  const { host, guest, question } = await knock();
  await question.getByRole('button', { name: 'Deny' }).click();
  await expect(guest.page.getByRole('alert')).toContainText('didn’t let you in');
  await expect(question).toHaveCount(0);
  await ui.connectedCount(host, 1);
});

test('the question survives a reload on both sides, and Allow lets them in', async () => {
  const { host, guest, question } = await knock();
  await host.page.reload();
  await expect(question).toContainText('Gil');
  await guest.page.reload();
  await expect(guest.page.getByTestId('waiting')).toContainText('Hana');
  await expect(question).toHaveCount(1);
  await ui.allow(host);
  await ui.connectedCount(host, 2);
  await ui.connectedCount(guest, 2);

  // Once let in, a reload on either side doesn't ask again.
  for (const p of [guest, host]) {
    await p.page.reload();
    await ui.connectedCount(host, 2);
    await ui.connectedCount(guest, 2);
    await expect(question).toHaveCount(0);
  }
});

test('a newcomer is told when the host leaves, and is asked in when they return', async () => {
  const { host, guest } = await knock();
  const link = host.page.url();
  const again = await host.context.newPage();
  await host.page.close();
  await expect(guest.page.getByTestId('waiting')).toContainText('isn’t here right now');
  host.page = again;
  await ui.visit(host, link);
  await ui.allow(host);
  await ui.connectedCount(guest, 2);
});
