import { expect, test } from '@playwright/test';

// Nearby makes or joins a Wi-Fi network, which only the desktop app can do (its Rust side is
// tested in `net/tests/nearby.rs` and the desktop session tests). In a browser, Home offers no
// Nearby button and the screen explains where to find it.
test('a browser offers no Nearby link and says it needs the app', async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem('bloop-pref:userName', JSON.stringify('Ada')));
  await page.goto('/');
  await expect(page.getByRole('button', { name: 'Add a person' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Nearby' })).toHaveCount(0);
  await page.goto('/nearby');
  await expect(page.getByRole('heading', { name: 'Nearby' })).toBeVisible();
  await expect(page.getByText('Open the bloop app on this computer to use it.')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Make a Nearby network' })).toHaveCount(0);
});
