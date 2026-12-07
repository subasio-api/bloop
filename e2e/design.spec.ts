import { expect, test, type Page } from '@playwright/test';

/** What a screen reader would call the focused element, and whether it shows a focus ring. */
async function focused(page: Page) {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    if (!el || el === document.body) return null;
    const cs = getComputedStyle(el);
    const label =
      el.getAttribute('aria-label') ||
      (el.textContent ?? '').trim() ||
      el.getAttribute('title') ||
      el.getAttribute('placeholder') ||
      '';
    return {
      label,
      ring: cs.outlineStyle !== 'none' && parseFloat(cs.outlineWidth) >= 2,
    };
  });
}

test('keyboard only: Tab to Create Room, open the room, tab through the header', async ({
  page,
}) => {
  await page.goto('/');
  await expect(page.getByTestId('wordmark')).toHaveText('bloop');

  let reached = false;
  for (let i = 0; i < 10 && !reached; i++) {
    await page.keyboard.press('Tab');
    const f = await focused(page);
    if (f?.label.startsWith('Create Room')) {
      expect(f.ring).toBe(true);
      reached = true;
    }
  }
  expect(reached).toBe(true);
  await page.keyboard.press('Enter');
  await expect(page.getByText('Waiting for someone to join')).toBeVisible();

  // The header says the room is end-to-end encrypted, in words.
  await expect(page.getByTestId('room-header')).toContainText('End-to-end encrypted');

  const seen: string[] = [];
  for (let i = 0; i < 25; i++) {
    await page.keyboard.press('Tab');
    const f = await focused(page);
    if (!f) continue;
    expect(f.label, 'every focusable control has a name').not.toBe('');
    expect(f.ring, `"${f.label}" shows a focus ring`).toBe(true);
    seen.push(f.label);
  }
  expect(seen.join('|')).toMatch(/Copy link/);
  expect(seen.join('|')).toMatch(/Leave/);
});

test('header controls meet the 44 px touch target and the header has no logo art', async ({
  page,
}) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Create Room' }).click();
  await expect(page.getByText('Waiting for someone to join')).toBeVisible();
  const header = page.getByTestId('room-header');
  for (const name of ['Leave', 'Settings']) {
    const box = await header.getByRole('button', { name }).first().boundingBox();
    expect(box, name).not.toBeNull();
    expect(box!.height).toBeGreaterThanOrEqual(43.5);
    expect(box!.width).toBeGreaterThanOrEqual(43.5);
  }
  // The wordmark is type: the home button holds text and no image or svg.
  const home = header.getByRole('button', { name: 'bloop home' });
  await expect(home).toHaveText('bloop');
  await expect(home.locator('svg, img')).toHaveCount(0);
});

test('Reduce effects is remembered and calms transitions', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Create Room' }).click();
  await expect(page.getByText('Waiting for someone to join')).toBeVisible();
  const html = page.locator('html');
  await page.getByTestId('settings').click();
  await page.getByRole('checkbox', { name: 'Reduce effects' }).check();
  await expect(html).toHaveAttribute('data-reduce', 'true');
  await page.keyboard.press('Escape');
  const dur = await page
    .getByRole('button', { name: 'Leave' })
    .evaluate((el) => parseFloat(getComputedStyle(el).transitionDuration));
  expect(dur).toBeLessThan(0.01);
  await page.reload();
  await expect(html).toHaveAttribute('data-reduce', 'true');
});
