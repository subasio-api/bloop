import { expect, test } from '@playwright/test';

// The installed browsers decode the shipped files and play them with their real Web Audio.
test('a received snippet plays the real bloop after a tap', async ({ browser }, info) => {
  const a = await browser.newContext({ viewport: { width: 1280, height: 900 } });
  const b = await browser.newContext({ viewport: { width: 390, height: 844 } });
  await b.addInitScript(() => {
    const started: number[] = [];
    const start = AudioBufferSourceNode.prototype.start;
    AudioBufferSourceNode.prototype.start = function (...args) {
      // Skip the one-sample silent buffer that unlocks iOS.
      if (this.buffer && this.buffer.length > 1) started.push(this.buffer.duration);
      start.apply(this, args);
    };
    Object.assign(window, { __started: started });
  });
  try {
    const host = await a.newPage();
    const guest = await b.newPage();
    await host.goto('/');
    await host.getByRole('button', { name: 'Create Room' }).click();
    await guest.goto(host.url());
    await expect(host.getByTestId('person-card')).toHaveCount(1);

    await guest.getByTestId('sound-toggle').click(); // the tap that unlocks audio
    await expect(guest.getByRole('checkbox', { name: 'Play sounds' })).toBeChecked();
    await guest.screenshot({ path: info.outputPath('sound-settings-phone.png') });
    await guest.keyboard.press('Escape');

    await host.getByLabel('Message or text to send').fill('hello');
    await host.getByRole('button', { name: 'Send', exact: true }).click();
    const durations = () =>
      guest.evaluate(() => (window as unknown as { __started: number[] }).__started);
    await expect.poll(async () => (await durations()).length).toBe(1);
    // The shipped file is a short blip (0.28 s, plus MP3 padding).
    expect((await durations())[0]).toBeGreaterThan(0.2);
    expect((await durations())[0]).toBeLessThan(0.5);
  } finally {
    await a.close();
    await b.close();
  }
});
