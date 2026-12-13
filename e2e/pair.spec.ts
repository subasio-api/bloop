import { expect, test, type Browser, type Page } from '@playwright/test';

// Add a person: two devices pair through the UI, by typed code and by pasted QR text, compare the
// safety number and save each other. Pairing needs no WebRTC, so this runs in every browser.
const open: { close(): Promise<void> }[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

async function device(browser: Browser, name: string) {
  const ctx = await browser.newContext();
  open.push(ctx);
  await ctx.addInitScript((n) => {
    if (!localStorage.getItem('bloop-pref:userName')) localStorage.setItem('bloop-pref:userName', JSON.stringify(n));
  }, name);
  const page = await ctx.newPage();
  await page.goto('/');
  await page.getByRole('button', { name: 'Add a person' }).click();
  await expect(page.getByRole('heading', { name: 'Add a person' })).toBeVisible();
  return page;
}

async function compareAndSave(page: Page, other: string) {
  await expect(page.getByLabel('Save as')).toHaveValue(other);
  await page.getByRole('button', { name: 'Numbers match, save' }).click();
  await expect(page.getByRole('region', { name: 'Your people' }).getByText(other)).toBeVisible();
}

test('two devices pair by code, see the same safety number, and the contact survives a reload', async ({
  browser,
}) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Alex');
  const frames: string[] = [];
  for (const p of [a, b]) p.on('websocket', (ws) => ws.on('framesent', (f) => frames.push(String(f.payload))));

  await a.getByRole('button', { name: 'Show a code' }).click();
  const code = (await a.getByTestId('pair-code').textContent())!.trim();
  expect(code).toMatch(/^\d{1,3}-[a-z]+-[a-z]+$/);
  await b.getByLabel('Or enter their code').fill(code.replaceAll('-', ' ').toUpperCase());
  await b.getByRole('button', { name: 'Pair', exact: true }).click();

  const number = a.getByTestId('safety-number');
  await expect(number).toHaveText(/^\d{3} \d{3}$/);
  await expect(b.getByTestId('safety-number')).toHaveText((await number.textContent())!);
  await compareAndSave(a, 'Alex');
  await compareAndSave(b, 'Sam');

  await a.reload();
  await expect(a.getByRole('region', { name: 'Your people' }).getByText('Alex')).toBeVisible();
  await expect(a.getByRole('region', { name: 'Your people' }).getByText('Checked')).toBeVisible();

  // The relays saw neither the secret words nor the names.
  const [, first, second] = code.split('-');
  for (const secret of [`${first}-${second}`, 'Alex', 'Sam']) expect(frames.join('\n')).not.toContain(secret);
});

test('pairs by pasted QR text; a wrong code fails on both sides', async ({ browser }) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Alex');

  await a.getByRole('button', { name: 'Show a code' }).click();
  const code = (await a.getByTestId('pair-code').textContent())!.trim();
  const [n, w1, w2] = code.split('-');
  await b.getByLabel('Or enter their code').fill(`${n}-${w1}-${w2 === 'acorn' ? 'amber' : 'acorn'}`);
  await b.getByRole('button', { name: 'Pair', exact: true }).click();
  await expect(a.getByRole('alert')).toContainText('The codes didn’t match');
  await expect(b.getByRole('alert')).toContainText('The codes didn’t match');
  await a.getByRole('button', { name: 'Back' }).last().click();
  await b.getByRole('button', { name: 'Back' }).last().click();

  await a.getByRole('button', { name: 'Show a code' }).click();
  await a.getByRole('button', { name: 'Show a QR code instead' }).click();
  await expect(a.getByRole('img', { name: 'Pairing QR code' })).toBeVisible();
  await a.getByText('Can’t scan? Paste it instead').click();
  const payload = await a.getByLabel('QR code text').inputValue();
  expect(payload).toMatch(/^BLOOP1[A-Z2-7]{103}$/);
  await b.getByLabel('Or enter their code').fill(payload);
  await b.getByRole('button', { name: 'Pair', exact: true }).click();
  await expect(b.getByTestId('safety-number')).toHaveText((await a.getByTestId('safety-number').textContent())!);
  await compareAndSave(b, 'Sam');
});

test('a pairing code pasted in the Join box starts pairing; a room link there opens the room', async ({
  browser,
}) => {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Alex');
  await a.getByRole('button', { name: 'Show a code' }).click();
  const code = (await a.getByTestId('pair-code').textContent())!.trim();

  await b.goto('/join');
  await b.getByLabel('Room code').fill(code);
  await b.getByRole('button', { name: 'Join' }).click();
  await expect(b.getByRole('heading', { name: 'Add a person' })).toBeVisible();
  await expect(b).toHaveURL(/\/pair$/); // the secret words never go into the address
  await expect(b.getByTestId('safety-number')).toHaveText((await a.getByTestId('safety-number').textContent())!);
  await compareAndSave(b, 'Sam');

  await b.goto('/join');
  await b.getByLabel('Room code').fill('https://bloop-ed3.pages.dev/r/42#tiger-pixel');
  await b.getByRole('button', { name: 'Join' }).click();
  await expect(b).toHaveURL(/\/r\/42#tiger-pixel$/);
});

/** Pairs Sam (a) with Alex (b) by code and saves both. */
async function pairAndSave(browser: Browser) {
  const a = await device(browser, 'Sam');
  const b = await device(browser, 'Alex');
  await a.getByRole('button', { name: 'Show a code' }).click();
  const code = (await a.getByTestId('pair-code').textContent())!.trim();
  await b.getByLabel('Or enter their code').fill(code.replaceAll('-', ' ').toUpperCase());
  await b.getByRole('button', { name: 'Pair', exact: true }).click();
  await compareAndSave(a, 'Alex');
  await compareAndSave(b, 'Sam');
  return a;
}

test('a new contact is not trusted; Trust and removing trust are saved at once', async ({ browser }) => {
  const a = await pairAndSave(browser);
  const people = a.getByRole('region', { name: 'Your people' });
  await expect(people.getByRole('button', { name: 'Trust Alex', exact: true })).toHaveAttribute('aria-pressed', 'false');
  await expect(a.getByTestId('trust-suggestion')).toHaveCount(0);

  await people.getByRole('button', { name: 'Trust Alex', exact: true }).click();
  await expect(people.getByRole('button', { name: 'Stop trusting Alex' })).toHaveAttribute('aria-pressed', 'true');
  await a.reload();
  await expect(people.getByRole('button', { name: 'Stop trusting Alex' })).toBeVisible();

  // Taken away and the page closed straight after: still untrusted when it comes back.
  await people.getByRole('button', { name: 'Stop trusting Alex' }).click();
  await a.reload();
  await expect(people.getByRole('button', { name: 'Trust Alex', exact: true })).toHaveAttribute('aria-pressed', 'false');
});

test('after many exchanges bloop suggests trust, only suggests, and "Not now" is remembered', async ({
  browser,
}) => {
  const a = await pairAndSave(browser);
  const people = a.getByRole('region', { name: 'Your people' });
  // Stand in for ten transfers: the contact record is where the count lives.
  await a.evaluate(
    () =>
      new Promise<void>((resolve, reject) => {
        const open = indexedDB.open('bloop-contacts');
        open.onerror = () => reject(open.error);
        open.onsuccess = () => {
          const tx = open.result.transaction('contacts', 'readwrite');
          const store = tx.objectStore('contacts');
          store.openCursor().onsuccess = (e) => {
            const cursor = (e.target as IDBRequest<IDBCursorWithValue | null>).result;
            if (!cursor) return;
            cursor.update({ ...cursor.value, exchanges: 10 });
          };
          tx.oncomplete = () => resolve();
        };
      }),
  );
  await a.reload();
  await expect(a.getByTestId('trust-suggestion')).toContainText('Alex');
  // Only offered: the contact's own button still says not trusted (it comes first in the list).
  await expect(people.getByRole('button', { name: 'Trust Alex', exact: true }).first()).toHaveAttribute(
    'aria-pressed',
    'false',
  );

  await a.getByRole('button', { name: 'Not now' }).click();
  await expect(a.getByTestId('trust-suggestion')).toHaveCount(0);
  await a.reload();
  await expect(people.getByText('Alex')).toBeVisible();
  await expect(a.getByTestId('trust-suggestion')).toHaveCount(0);
});

test('a second tab of the same browser cannot add people', async ({ browser }) => {
  const a = await device(browser, 'Sam');
  const second = await a.context().newPage();
  await second.goto('/pair');
  await expect(second.getByRole('alert')).toContainText('open in another tab');
});
