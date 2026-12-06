import { expect, test, type Browser, type Page } from '@playwright/test';

const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

/** `a` hosts, the others join. `frames` is everything `a` sent or got through the server. */
async function room(browser: Browser, n = 2) {
  const frames: string[] = [];
  const pages: Page[] = [];
  for (let i = 0; i < n; i++) {
    const ctx = await browser.newContext({ viewport: { width: 1200, height: 1100 } });
    open.push(ctx);
    pages.push(await ctx.newPage());
  }
  const [a, ...rest] = pages;
  a.on('websocket', (ws) => {
    ws.on('framesent', (f) => frames.push(String(f.payload)));
    ws.on('framereceived', (f) => frames.push(String(f.payload)));
  });
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  for (const p of rest) await p.goto(a.url());
  for (const p of pages) await expect(p.getByTestId('person-card')).toHaveCount(n - 1);
  return { a, b: rest[0], c: rest[1], frames };
}

const start = async (p: Page, game: string) => {
  await p.getByRole('button', { name: 'Games' }).click();
  await p.getByRole('button', { name: new RegExp(game) }).click();
};
const accept = (p: Page) => p.getByRole('alertdialog').getByRole('button', { name: 'Accept' }).click();
const notThrough = (frames: string[]) => {
  const seen = frames.join('\n');
  for (const word of ['invite', 'roster', 'reveal', 'scissors', 'doodle', 'stroke', 'Tic-tac'])
    expect(seen).not.toContain(word);
};

test('a full tic-tac-toe game between two people, with a score badge', async ({ browser }) => {
  const { a, b, frames } = await room(browser);
  await start(a, 'Tic-tac-toe');
  await expect(b.getByRole('alertdialog')).toContainText('wants to play Tic-tac-toe');
  await accept(b);
  await expect(a.getByTestId('ttt-status')).toContainText('Your turn');
  await expect(b.getByTestId('ttt-status')).toContainText('’s turn');

  const cell = (p: Page, i: number) => p.getByTestId('ttt-cell').nth(i);
  await cell(a, 0).click();
  await expect(cell(b, 0)).toHaveText('X');
  // Not b's turn yet for a's second move: it is disabled.
  await expect(cell(a, 4)).toBeDisabled();
  await cell(b, 4).click();
  await cell(a, 1).click();
  await cell(b, 5).click();
  await cell(a, 2).click();
  await expect(a.getByTestId('ttt-status')).toHaveText('You won!');
  await expect(b.getByTestId('ttt-status')).toContainText('won.');
  await expect(a.getByTestId('you-orb').getByTestId('score')).toHaveText('1');
  await expect(b.getByTestId('person-card').getByTestId('score')).toHaveText('1');

  // A new round clears the board but keeps the score.
  await b.getByRole('button', { name: 'Play again' }).click();
  await expect(cell(a, 0)).toHaveText('');
  await expect(cell(b, 2)).toHaveText('');
  await expect(a.getByTestId('you-orb').getByTestId('score')).toHaveText('1');
  notThrough(frames);
});

test('declining a challenge tells the challenger, and leaving ends the game cleanly', async ({
  browser,
}) => {
  const { a, b } = await room(browser);
  await start(a, 'Tic-tac-toe');
  await b.getByRole('alertdialog').getByRole('button', { name: 'Decline' }).click();
  await expect(a.getByTestId('game-note')).toHaveText('Nobody wants to play right now.');
  await a.getByRole('button', { name: 'Close' }).last().click();
  await expect(a.getByTestId('game')).toHaveCount(0);

  await start(b, 'Tic-tac-toe');
  await accept(a);
  await expect(b.getByTestId('ttt-status')).toBeVisible();
  await a.getByRole('button', { name: 'Leave game' }).click();
  await expect(b.getByTestId('game-note')).toContainText('left the game');
  await expect(b.getByTestId('game')).toHaveAttribute('data-phase', 'over');
});

test('closing the tab mid-game ends the game for the other person', async ({ browser }) => {
  const { a, b } = await room(browser);
  await start(a, 'Tic-tac-toe');
  await accept(b);
  await expect(a.getByTestId('ttt-status')).toBeVisible();
  await b.close();
  // Either the game says they left, or (if their orb is gone first) the room is empty again: never stuck mid-game.
  await expect
    .poll(
      async () =>
        (await a.getByTestId('game').getAttribute('data-phase', { timeout: 500 }).catch(() => null)) === 'over' ||
        (await a.getByTestId('person-card').count()) === 0,
      { timeout: 20_000 },
    )
    .toBe(true);
  await expect(a.getByTestId('ttt-cell')).toHaveCount(0);
});

test('a rock paper scissors round: moves stay hidden until both have picked', async ({ browser }) => {
  const { a, b, frames } = await room(browser);
  await start(a, 'Rock paper scissors');
  await accept(b);
  await a.getByTestId('rps-rock').click();
  await expect(a.getByTestId('rps-status')).toContainText('Waiting for');
  // b hasn't picked yet, so nothing is revealed anywhere.
  await expect(a.getByTestId('rps-reveal')).toHaveCount(0);
  await expect(b.getByTestId('rps-reveal')).toHaveCount(0);
  await b.getByTestId('rps-scissors').click();
  await expect(a.getByTestId('rps-status')).toHaveText('You win this round!');
  await expect(b.getByTestId('rps-status')).toContainText('wins this round');
  await expect(a.getByTestId('rps-reveal')).toContainText('You: Rock');
  await expect(a.getByTestId('rps-reveal')).toContainText(': Scissors');
  await expect(a.getByTestId('you-orb').getByTestId('score')).toHaveText('1');

  await a.getByRole('button', { name: 'Next round' }).click();
  await expect(b.getByTestId('rps-rock')).toBeEnabled();
  await b.getByTestId('rps-paper').click();
  await a.getByTestId('rps-paper').click();
  await expect(a.getByTestId('rps-status')).toHaveText('A tie.');
  notThrough(frames);
});

test('a reaction race with three people: a false start loses', async ({ browser }) => {
  const { a, b, c, frames } = await room(browser, 3);
  await start(a, 'Reaction race');
  await accept(b);
  await accept(c);
  await expect(a.getByTestId('game')).toHaveAttribute('data-phase', 'play');
  await a.getByRole('button', { name: 'Start the race' }).click();

  const pad = (p: Page) => p.getByTestId('react-pad');
  await expect(pad(b)).toHaveAttribute('data-stage', 'wait');
  await expect(pad(c)).toHaveAttribute('data-stage', 'wait');
  // b taps before the glow.
  await pad(b).dispatchEvent('pointerdown', { button: 0, pointerType: 'mouse' });
  await expect(pad(b)).toContainText('Too early');

  await expect(pad(c)).toHaveAttribute('data-stage', 'go', { timeout: 10_000 });
  await expect(pad(a)).toHaveAttribute('data-stage', 'go');
  await pad(c).dispatchEvent('pointerdown', { button: 0, pointerType: 'mouse' });
  await pad(a).dispatchEvent('pointerdown', { button: 0, pointerType: 'mouse' });

  for (const p of [a, b, c]) {
    await expect(pad(p)).toHaveAttribute('data-stage', 'done');
    const times = p.getByTestId('react-times').locator('li');
    await expect(times).toHaveCount(3);
    await expect(p.getByTestId('react-times')).toContainText('False start');
    await expect(pad(p)).not.toHaveText(/^Too early/);
  }
  // Whoever won, it wasn't the false starter.
  await expect(b.getByTestId('game')).not.toContainText('You won!');
  await expect(a.getByTestId('score')).toHaveCount(3);
  notThrough(frames);
});

test('doodle strokes reach the other person, and clearing clears both', async ({ browser }) => {
  const { a, b, frames } = await room(browser);
  await start(a, 'Doodle board');
  await accept(b);
  const canvas = (p: Page) => p.getByTestId('doodle-canvas');
  await expect(canvas(b)).toBeVisible();
  await a.getByRole('button', { name: 'Colour: red' }).click();
  const box = (await canvas(a).boundingBox())!;
  await a.mouse.move(box.x + 100, box.y + 100);
  await a.mouse.down();
  await a.mouse.move(box.x + 300, box.y + 200, { steps: 8 });
  await a.mouse.up();
  await expect(canvas(a)).toHaveAttribute('data-strokes', '1');
  await expect(canvas(b)).toHaveAttribute('data-strokes', '1');
  // The stroke is really painted on b's canvas, not just counted.
  const hasInk = await canvas(b).evaluate((cv: HTMLCanvasElement) => {
    const d = cv.getContext('2d')!.getImageData(0, 0, cv.width, cv.height).data;
    for (let i = 0; i < d.length; i += 4) if (d[i] > 200 && d[i + 1] < 120) return true;
    return false;
  });
  expect(hasInk).toBe(true);

  await b.getByRole('button', { name: 'Clear board' }).click();
  await expect(canvas(a)).toHaveAttribute('data-strokes', '0');
  notThrough(frames);
});
