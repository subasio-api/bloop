// Visual review screenshots in both themes and two viewports. Run: SHOTS=screenshots npx playwright test shots
import { expect, test, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const out = process.env.SHOTS;
test.skip(!out, 'Set SHOTS=<dir> to capture screenshots');

const VIEWPORTS = {
  desktop: { viewport: { width: 1440, height: 900 } },
  phone: { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true },
} as const;

for (const theme of ['light', 'dark'] as const) {
  for (const [vp, opts] of Object.entries(VIEWPORTS)) {
    test(`screenshots ${theme} ${vp}`, async ({ browser }) => {
      const dir = `${out}/${theme}`;
      mkdirSync(dir, { recursive: true });
      // Let spring animations settle first, so shots show the resting state.
      const shot = async (p: Page, name: string, settle = 700) => {
        await p.waitForTimeout(settle);
        await p.screenshot({ path: `${dir}/${vp}-${name}.png` });
      };
      const ctx = (o: object) => browser.newContext({ colorScheme: theme, ...o });
      const a = await (await ctx(opts)).newPage();
      const b = await (await ctx(VIEWPORTS.phone)).newPage();
      const c = await (await ctx(VIEWPORTS.desktop)).newPage();

      await a.goto('/');
      await shot(a, 'home');
      await a.goto('/join');
      await a.getByLabel('Room code').fill('tiger-42-moon');
      await shot(a, 'join');
      await a.goto('/');
      await a.getByRole('button', { name: 'Create Room' }).click();
      await expect(a.getByText('Waiting for someone')).toBeVisible();
      await shot(a, 'room-empty');

      await b.goto(a.url());
      await expect(a.getByTestId('person-card')).toHaveCount(1);
      await a.waitForTimeout(500);
      await shot(a, 'join-popup');
      await c.goto(a.url());
      await expect(a.getByTestId('person-card')).toHaveCount(2);
      await a.waitForTimeout(500);
      await shot(a, 'room-3-peers');

      await a.getByLabel('Message or text to send').fill('Hello there');
      await a.getByRole('button', { name: 'Send', exact: true }).click();
      await b.getByLabel('Chat message', { exact: true }).fill('hi!');
      await b.getByLabel('Chat message', { exact: true }).press('Enter');
      await c.getByLabel('Chat message', { exact: true }).pressSequentially('typing a reply');
      if (vp === 'phone') await a.getByRole('button', { name: /Chat/ }).click();
      await a.waitForTimeout(700);
      await shot(a, 'chat');
      if (vp === 'phone') await a.getByRole('button', { name: /Chat/ }).click();

      const big = join(test.info().outputDir, 'big.bin');
      mkdirSync(test.info().outputDir, { recursive: true });
      writeFileSync(big, randomBytes(150 * 1024 * 1024));
      await a.getByTestId('file-input').setInputFiles(big);
      await expect
        .poll(
          async () =>
            Number(
              await c
                .getByRole('progressbar')
                .first()
                .getAttribute('aria-valuenow')
                .catch(() => 0),
            ),
          { timeout: 60_000 },
        )
        .toBeGreaterThan(5);
      await shot(a, 'transfer', 0);
      await shot(c, 'transfer-receiver', 0);
      await expect(c.getByTestId('save')).toBeVisible({ timeout: 120_000 });
      await shot(a, 'transfer-done');

      await a.getByRole('button', { name: 'QR' }).click();
      await a.waitForTimeout(400);
      await shot(a, 'qr');
    });
  }
}
