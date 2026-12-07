// Visual review screenshots in both themes and two viewports. Run: SHOTS=screenshots npx playwright test shots
import { expect, test, type Locator, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const out = process.env.SHOTS;
const seen = (l: Locator, ms: number) =>
  l.waitFor({ timeout: ms }).then(
    () => true,
    () => false,
  );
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
        // The "joined" toast fades on its own after 8 s; clear it so later shots show what they're about.
        if (name !== 'join-popup' && name !== 'room-3-peers') {
          const toast = p.getByRole('status').getByRole('button', { name: 'Dismiss' });
          for (let i = 0; i < 3 && (await toast.first().isVisible()); i++) {
            await toast.first().evaluate((el) => (el as HTMLElement).click());
            await p.waitForTimeout(300);
          }
        }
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

      // Security panel on the first orb.
      await a
        .getByRole('button', { name: /^Security with/ })
        .first()
        .click();
      await expect(a.getByTestId('security-panel')).toBeVisible();
      await shot(a, 'security-panel');
      await a.keyboard.press('Escape');

      // Decor editor: ocean wallpaper plus a few stickers.
      await a.getByRole('button', { name: 'Decorate' }).click();
      await a.getByTestId('decor-extras').locator('summary').click();
      await a.getByRole('button', { name: 'Wallpaper: Ocean' }).click();
      await a.getByRole('button', { name: 'Add Plant' }).click();
      await a.getByRole('button', { name: 'Add Fish tank' }).click();
      await shot(a, 'decor');
      await a.getByRole('button', { name: 'Wallpaper: Plain' }).click();
      await a.getByRole('button', { name: 'Done' }).click();

      // Each game, with the other devices accepting.
      const accept = async () => {
        for (const p of [b, c]) {
          const btn = p.getByRole('alertdialog').getByRole('button', { name: 'Accept' });
          if (await seen(btn, 8000)) await btn.click();
        }
      };
      const endGame = async () => {
        const game = a.getByTestId('game');
        for (let i = 0; i < 2 && (await game.count()) > 0; i++)
          await game.getByRole('button', { name: /^(Leave game|Close)$/ }).click();
        await expect(game).toHaveCount(0);
        await a.waitForTimeout(800);
        // The others still show the finished game until they close it.
        for (const p of [b, c]) {
          const g = p.getByTestId('game');
          if (await seen(g, 1500))
            await g.getByRole('button', { name: /^(Leave game|Close)$/ }).click();
          await expect(g).toHaveCount(0);
        }
      };
      const play = async (game: RegExp) => {
        await a.getByRole('button', { name: 'Games' }).click();
        await a.getByRole('button', { name: game }).click();
        await accept();
      };
      await a.getByRole('button', { name: 'Games' }).click();
      await shot(a, 'games-menu', 500);
      await a.getByTestId('games-menu').getByRole('button', { name: 'Close' }).click();
      await play(/Doodle board/);
      const cv = a.getByTestId('doodle-canvas');
      await expect(cv).toBeVisible();
      const box = (await cv.boundingBox())!;
      await a.mouse.move(box.x + 40, box.y + 60);
      await a.mouse.down();
      await a.mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 10 });
      await a.mouse.move(box.x + box.width - 40, box.y + 50, { steps: 10 });
      await a.mouse.up();
      await shot(a, 'game-doodle', 400);
      await endGame();
      await play(/Reaction race/);
      await expect(a.getByTestId('game')).toHaveAttribute('data-phase', 'play');
      await shot(a, 'game-reaction', 400);
      await endGame();

      // Tic-tac-toe and rock paper scissors are two-player: challenge the first person.
      const challenge = async (game: RegExp) => {
        await a.getByRole('button', { name: 'Games' }).click();
        await a.getByRole('button', { name: game }).click();
        await a.getByTestId('games-menu').locator('.tone-violet').first().click();
        await accept();
      };
      await challenge(/Tic-tac-toe/);
      if (await seen(a.getByTestId('ttt-cell').first(), 5000)) {
        await a.getByTestId('ttt-cell').nth(4).click();
        await shot(a, 'game-tictactoe', 400);
      }
      await endGame();
      await challenge(/Rock paper scissors/);
      if (await seen(a.getByTestId('rps-rock'), 5000)) {
        await a.getByTestId('rps-rock').click();
        await shot(a, 'game-rps', 400);
      }
      await endGame();

      await a.getByLabel('Message or text to send').fill('Hello there');
      await a.getByRole('button', { name: 'Send', exact: true }).click();
      await b
        .getByRole('navigation', { name: 'Sections' })
        .getByRole('button', { name: /^Chat/ })
        .click();
      await b.getByLabel('Chat message', { exact: true }).fill('hi!');
      await b.getByLabel('Chat message', { exact: true }).press('Enter');
      await c.getByLabel('Chat message', { exact: true }).pressSequentially('typing a reply');
      // Phones show one section at a time.
      const section = async (name: 'Room' | 'Files' | 'Chat') => {
        if (vp === 'phone')
          await a
            .getByRole('navigation', { name: 'Sections' })
            .getByRole('button', { name })
            .click();
      };
      await section('Chat');
      await a.waitForTimeout(700);
      await shot(a, 'chat');
      await section('Files');
      await shot(a, 'files');
      await section('Room');

      // A merged person, expanded: hold one orb over another.
      const orbBtn = a.getByTestId('person-card').getByRole('button', { name: /Tap to/ });
      // On a phone the room is taller than the screen: bring the first desk into view before measuring.
      await orbBtn.nth(0).scrollIntoViewIfNeeded();
      const src = (await orbBtn.nth(0).boundingBox())!;
      const dst = (await orbBtn.nth(1).boundingBox())!;
      await a.mouse.move(src.x + src.width / 2, src.y + src.height / 2);
      await a.mouse.down();
      await a.mouse.move(src.x + src.width / 2 + 12, src.y + src.height / 2 + 12, { steps: 4 });
      await a.mouse.move(dst.x + dst.width / 2, dst.y + dst.height / 2, { steps: 12 });
      await a.waitForTimeout(600);
      await a.mouse.up();
      await expect(a.getByTestId('person-card')).toHaveCount(1);
      await a.getByRole('button', { name: /devices of/ }).click();
      await shot(a, 'merged-expanded');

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
