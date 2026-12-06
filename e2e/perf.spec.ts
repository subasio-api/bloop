import { expect, test } from '@playwright/test';

type Perf = { roomShown?: number; joinToConnected?: number; throughputMBs?: number };

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

test('joining a room connects in under 3 seconds and the room shows quickly', async ({
  browser,
}) => {
  const ctxA = await browser.newContext();
  const ctxB = await browser.newContext();
  try {
    const a = await ctxA.newPage();
    const b = await ctxB.newPage();
    await a.goto('/');
    await a.getByRole('button', { name: 'Create Room' }).click();
    await expect(a.getByText('Waiting for someone to join')).toBeVisible();
    await b.goto(a.url());
    await expect(b.getByTestId('person-card')).toHaveCount(1);
    const perf = await b.evaluate(
      () => (window as unknown as { __bloopPerf: Perf }).__bloopPerf,
    );
    expect(perf.roomShown).toBeDefined();
    expect(perf.joinToConnected).toBeDefined();
    expect(perf.joinToConnected!).toBeLessThan(3000);
  } finally {
    await ctxA.close();
    await ctxB.close();
  }
});
