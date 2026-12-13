import { expect, test, type BrowserContext, type Page } from '@playwright/test';
import { randomBytes } from 'node:crypto';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

// Two windows or tabs of ONE browser profile (an incognito session counts too) share localStorage,
// IndexedDB and OPFS. Every test here puts both devices in the same browser context.

test.beforeEach(({ browserName }) => {
  test.skip(browserName === 'webkit', 'Playwright WebKit on Windows has no WebRTC');
});

const open: BrowserContext[] = [];
test.afterEach(async () => {
  await Promise.all(open.splice(0).map((c) => c.close()));
});

/** A small but structurally valid one-page PDF. */
function pdfBytes(): Buffer {
  const objs = [
    '<< /Type /Catalog /Pages 2 0 R >>',
    '<< /Type /Pages /Kids [3 0 R] /Count 1 >>',
    '<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>',
    '', // content stream, filled below
    '<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>',
  ];
  const stream = 'BT /F1 18 Tf 20 50 Td (Bloop test) Tj ET';
  objs[3] = `<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`;
  let out = '%PDF-1.4\n';
  const offsets: number[] = [];
  objs.forEach((o, i) => {
    offsets.push(out.length);
    out += `${i + 1} 0 obj\n${o}\nendobj\n`;
  });
  const xref = out.length;
  out += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n`;
  for (const o of offsets) out += `${String(o).padStart(10, '0')} 00000 n \n`;
  out += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, 'latin1');
}

function fixture(name: string, data: Buffer) {
  mkdirSync(test.info().outputDir, { recursive: true });
  const path = join(test.info().outputDir, name);
  writeFileSync(path, data);
  return path;
}

async function pair(browser: import('@playwright/test').Browser) {
  const ctx = await browser.newContext();
  open.push(ctx);
  const a = await ctx.newPage();
  const b = await ctx.newPage();
  const frames: string[] = [];
  for (const p of [a, b]) {
    p.on('websocket', (ws) => {
      ws.on('framesent', (f) => frames.push(String(f.payload)));
      ws.on('framereceived', (f) => frames.push(String(f.payload)));
    });
  }
  await a.goto('/');
  await a.getByRole('button', { name: 'Create Room' }).click();
  await expect(a.getByText('Waiting for someone to join')).toBeVisible();
  await b.goto(a.url());
  await expect(a.getByTestId('person-card')).toHaveCount(1);
  await expect(b.getByTestId('person-card')).toHaveCount(1);
  return { a, b, frames };
}

/** Bytes of the biggest-or-matching file in this page's OPFS, as a quick integrity check. */
async function opfsFile(page: Page, size: number) {
  return page.evaluate(async (want) => {
    const dir = await navigator.storage.getDirectory();
    const it = dir as unknown as { entries(): AsyncIterable<[string, FileSystemFileHandle]> };
    for await (const [, h] of it.entries()) {
      const f = await h.getFile();
      if (f.size === want) {
        const head = new Uint8Array(await f.slice(0, 8).arrayBuffer());
        return { size: f.size, head: String.fromCharCode(...head.slice(0, 5)) };
      }
    }
    return null;
  }, size);
}

/**
 * The same check on what the app itself holds, wherever it keeps it: small files wait in the
 * storage worker's memory (not in OPFS, where opening and deleting a file is slow in Firefox),
 * bigger ones on disk.
 */
async function storedFile(page: Page, size: number) {
  return page.evaluate(async (want) => {
    const { storage } = await import('/src/lib/storage.ts');
    for (const name of await storage.names()) {
      const f = await storage.file(name);
      if (f.size === want) {
        const head = new Uint8Array(await f.slice(0, 8).arrayBuffer());
        return { size: f.size, head: String.fromCharCode(...head.slice(0, 5)) };
      }
    }
    return null;
  }, size);
}

/** Fires a real drop or paste event carrying one file built in the page. */
async function dropOrPaste(
  page: Page,
  how: 'drop' | 'paste',
  file: { name: string; type: string; bytes: number[] },
) {
  await page.evaluate(
    ([how, file]) => {
      const dt = new DataTransfer();
      dt.items.add(new File([new Uint8Array(file.bytes)], file.name, { type: file.type }));
      if (how === 'drop') {
        const box = document.querySelector('section[aria-label="Send files or text"]')!;
        for (const type of ['dragenter', 'dragover', 'drop'])
          box.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
      } else {
        const ta = document.querySelector('textarea[aria-label="Message or text to send"]')!;
        (ta as HTMLTextAreaElement).focus();
        const ev = new ClipboardEvent('paste', { bubbles: true, cancelable: true });
        // Firefox copies (and empties) the clipboardData of a constructed event; attach ours instead.
        Object.defineProperty(ev, 'clipboardData', { value: dt });
        ta.dispatchEvent(ev);
      }
    },
    [how, file] as const,
  );
}

test('a PDF picked in one tab arrives intact in another tab of the same browser', async ({
  browser,
}) => {
  const { a, b, frames } = await pair(browser);
  const pdf = pdfBytes();
  await a.getByTestId('file-input').setInputFiles(fixture('report.pdf', pdf));
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  await expect(b.getByTestId('inbox-file')).toContainText('report.pdf');
  expect(await storedFile(b, pdf.length)).toEqual({ size: pdf.length, head: '%PDF-' });
  expect(frames.join('\n')).not.toContain('report.pdf');
});

test('a PDF dropped onto the drop box arrives', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const pdf = pdfBytes();
  await dropOrPaste(a, 'drop', { name: 'dropped.pdf', type: 'application/pdf', bytes: [...pdf] });
  await expect(b.getByTestId('inbox-file')).toContainText('dropped.pdf');
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  expect(await storedFile(b, pdf.length)).toEqual({ size: pdf.length, head: '%PDF-' });
});

test('a PDF pasted into the box arrives', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const pdf = pdfBytes();
  await dropOrPaste(a, 'paste', { name: 'pasted.pdf', type: 'application/pdf', bytes: [...pdf] });
  await expect(b.getByTestId('inbox-file')).toContainText('pasted.pdf');
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  expect(await storedFile(b, pdf.length)).toEqual({ size: pdf.length, head: '%PDF-' });
});

test('a file name with spaces and unicode arrives, in both directions', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const name = 'Quarterly report – ünïcödé 日本語 (final).pdf';
  const pdf = pdfBytes();
  await a.getByTestId('file-input').setInputFiles(fixture(name, pdf));
  await expect(b.getByTestId('inbox-file')).toContainText(name);
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  // And back the other way, so both tabs have written and read files.
  await b.getByTestId('file-input').setInputFiles(fixture('back.pdf', pdf));
  await expect(a.getByTestId('inbox-file').filter({ hasText: 'back.pdf' })).toBeVisible();
  await expect(a.getByTestId('save')).toBeVisible({ timeout: 30_000 });
});

test('an empty (0 byte) file arrives', async ({ browser }) => {
  const { a, b } = await pair(browser);
  await a.getByTestId('file-input').setInputFiles(fixture('empty.txt', Buffer.alloc(0)));
  await expect(b.getByTestId('inbox-file')).toContainText('empty.txt');
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
});

test('a file too big for memory is kept in the shared OPFS, intact, and the small one beside it is not', async ({
  browser,
}) => {
  const { a, b } = await pair(browser);
  const big = pdfBytes();
  // Starts like a PDF, 9 MB long: over the 8 MB that small files may take in memory.
  const size = 9 * 1024 * 1024;
  const bytes = Buffer.concat([big, randomBytes(size - big.length)]);
  await a.getByTestId('file-input').setInputFiles([fixture('big.pdf', bytes), fixture('small.pdf', big)]);
  await expect(b.getByTestId('save')).toHaveCount(2, { timeout: 60_000 });
  expect(await opfsFile(b, size)).toEqual({ size, head: '%PDF-' });
  expect(await storedFile(b, size)).toEqual({ size, head: '%PDF-' });
  expect(await storedFile(b, big.length)).toEqual({ size: big.length, head: '%PDF-' });
  expect(await opfsFile(b, big.length)).toBeNull();
});

test('a 120 MB file arrives intact', async ({ browser }) => {
  test.setTimeout(300_000);
  const { a, b } = await pair(browser);
  const size = 120 * 1024 * 1024;
  await a.getByTestId('file-input').setInputFiles(fixture('huge.bin', randomBytes(size)));
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 240_000 });
  expect((await opfsFile(b, size))?.size).toBe(size);
});

test('a failed transfer says why on both sides, and Retry recovers', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const pdf = pdfBytes();
  // Make the receiving tab fail to store the next file (as if its disk were full).
  await b.evaluate(() =>
    (window as unknown as { __bloop: { failNextWrite(): void } }).__bloop.failNextWrite(),
  );
  await a.getByTestId('file-input').setInputFiles(fixture('report.pdf', pdf));
  const sendErr = a.getByTestId('transfer-error');
  const recvErr = b.getByTestId('transfer-error');
  await expect(sendErr).toContainText(/Couldn.t send report\.pdf: .+ Try again/);
  await expect(recvErr).toContainText(/Couldn.t receive report\.pdf: .+ Try again/);
  await expect(b.getByTestId('save')).toHaveCount(0);
  await sendErr.getByRole('button', { name: 'Retry' }).click();
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  await expect(sendErr).toHaveCount(0);
  await expect(recvErr).toHaveCount(0);
  expect(await storedFile(b, pdf.length)).toEqual({ size: pdf.length, head: '%PDF-' });
});

test('the receiver can retry a failed transfer too', async ({ browser }) => {
  const { a, b } = await pair(browser);
  const pdf = pdfBytes();
  await b.evaluate(() =>
    (window as unknown as { __bloop: { failNextWrite(): void } }).__bloop.failNextWrite(),
  );
  await a.getByTestId('file-input').setInputFiles(fixture('report.pdf', pdf));
  await expect(b.getByTestId('transfer-error')).toContainText('Couldn’t receive report.pdf');
  await b.getByTestId('transfer-error').getByRole('button', { name: 'Retry' }).click();
  await expect(b.getByTestId('save')).toBeVisible({ timeout: 30_000 });
  await expect(a.getByTestId('transfer-error')).toHaveCount(0);
});
