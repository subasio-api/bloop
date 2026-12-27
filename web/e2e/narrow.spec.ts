// Offline check at 320px (the narrowest phone): the device list with long
// names, the rename and disconnect questions, and the empty Recent text must
// fit the screen, keep 44px touch targets, and raise no console error. Runs on
// the stand-in engine of mock-app.html; no socket opens.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const LONG = "Alexandria's very long named MacBook Pro in the study upstairs";
const DEVICES = [
  { id: "ab".repeat(32), name: LONG, route: "r-mac" },
  { id: "cd".repeat(32), name: "Windows PC", route: "r-pc" },
];

test.use({ viewport: { width: 320, height: 568 } });

async function open(page: Page) {
  await page.addInitScript((devices) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify(devices));
  }, DEVICES);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  return errors;
}

const fits = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);

/** Every visible button and input inside `scope` lies within the screen. */
async function insideScreen(page: Page, scope: string) {
  const bad = await page.evaluate((sel) => {
    const out: string[] = [];
    for (const el of document.querySelectorAll(
      `${sel} button, ${sel} input`,
    )) {
      const r = el.getBoundingClientRect();
      if (r.width === 0) continue;
      if (r.left < -0.5 || r.right > innerWidth + 0.5)
        out.push(`${el.tagName} ${el.getAttribute("aria-label") ?? el.textContent}`);
    }
    return out;
  }, scope);
  expect(bad).toEqual([]);
}

test("the device list and empty Recent fit at 320px", async ({ page }) => {
  const errors = await open(page);
  const computers = page.getByRole("region", { name: "Devices" });
  await expect(computers.getByText("Windows PC")).toBeVisible();
  await expect(computers.getByText("Alexandria's very long")).toBeVisible();
  await expect(page.getByRole("region", { name: "Recent" })).toContainText(
    "Nothing sent or received yet.",
  );
  expect(await fits(page)).toBe(true);
  await insideScreen(page, '[aria-label="Devices"]');
  await insideScreen(page, '[aria-label="Recent"]');

  // The row's small status text wraps rather than pushing the buttons out.
  const buttons = computers.getByRole("button", { name: /^More about / });
  for (const b of await buttons.all()) {
    const box = (await b.boundingBox())!;
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
  }
  expect(errors).toEqual([]);
});

test("rename and disconnect questions fit at 320px", async ({ page }) => {
  const errors = await open(page);
  await page.getByRole("button", { name: `More about ${LONG}` }).click();
  await page.getByRole("button", { name: `Rename ${LONG}` }).click();
  const input = page.getByLabel("Name for this computer");
  await expect(input).toHaveValue(LONG);
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  await page.getByRole("button", { name: "Cancel rename" }).click();

  await page.getByRole("button", { name: `Disconnect ${LONG}`, exact: true }).click();
  await expect(
    page.getByRole("button", { name: `Confirm disconnect ${LONG}` }),
  ).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  await page.getByRole("button", { name: `Keep ${LONG}` }).click();
  await page.getByRole("button", { name: "Back" }).click();
  await expect(page.getByText("Windows PC")).toBeVisible();
  expect(errors).toEqual([]);
});

test("an incoming request with long names fits at 320px", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(new URL("request.html", ORIGIN).href);
  const panel = page.locator("section.panel", { hasText: "2 files" });
  await expect(panel.getByRole("heading")).toContainText("Alexandra's very long");
  await panel.getByText("See files").click();
  await expect(panel.getByRole("checkbox")).toHaveCount(2);
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "section.panel");
  // Accept and Decline stay within the panel and are easy to tap.
  for (const name of ["Accept", "Decline"]) {
    const box = (await panel.getByRole("button", { name }).boundingBox())!;
    expect(box.height).toBeGreaterThanOrEqual(44);
    expect(box.x + box.width).toBeLessThanOrEqual(320);
  }
  expect(errors).toEqual([]);
});

test("a sending row with a long file name fits at 320px", async ({ page }) => {
  const errors = await open(page);
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: { push: unknown } }).__mock
        .push === "function",
  );
  await page.locator('input[type="file"]').setInputFiles([
    {
      name: "x".repeat(90) + ".mov",
      mimeType: "video/quicktime",
      buffer: Buffer.from("video"),
    },
  ]);
  await expect(page.getByRole("heading", { name: "Send to" })).toBeVisible();
  // With two computers there is no guessing: the tap on a row is the choice.
  await page.getByTitle("Send to Windows PC").click();
  await page.waitForFunction(
    () =>
      (window as unknown as { __mock: { sent: string[] } }).__mock.sent.length >
      0,
  );
  const id = await page.evaluate(
    () => (window as unknown as { __mock: { sent: string[] } }).__mock.sent[0],
  );
  await page.evaluate(
    (c) => (window as unknown as { __mock: { push(c: object): void } }).__mock.push(c),
    { id, state: "Sending", done: 2, total: 5 },
  );
  const row = page.locator("section.transfer");
  await expect(row.locator("progress")).toHaveCount(1);
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "section.transfer");
  // The cancel button is a full-size touch target, inside the screen.
  const cancel = (await row.getByRole("button", { name: /^Cancel / }).boundingBox())!;
  expect(cancel.width).toBeGreaterThanOrEqual(44);
  expect(cancel.height).toBeGreaterThanOrEqual(44);
  // The progress bar spans the row without leaving the screen.
  const bar = (await row.locator("progress").boundingBox())!;
  expect(bar.x).toBeGreaterThanOrEqual(0);
  expect(bar.x + bar.width).toBeLessThanOrEqual(320);
  expect(errors).toEqual([]);
});

test("a received row with Save and the remove question fits at 320px", async ({
  page,
}) => {
  const errors = await open(page);
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: { push: unknown } }).__mock
        .push === "function",
  );
  const name = "y".repeat(90) + ".jpg";
  type M = {
    push(c: object): void;
    receive(id: string, n: string, t: string): Promise<void>;
  };
  const push = (c: object) =>
    page.evaluate(
      (x) => (window as unknown as { __mock: M }).__mock.push(x),
      c,
    );
  await push({
    id: "in-9",
    state: "Request",
    from: DEVICES[1].id,
    files: [{ name, size: 5 }],
    total: 5,
  });
  await page
    .locator("section.panel", { hasText: "y".repeat(20) })
    .getByRole("button", { name: "Accept" })
    .click();
  await push({ id: "in-9", state: "Receiving", done: 2, total: 5 });
  await page.evaluate(
    ([id, n]) =>
      (window as unknown as { __mock: M }).__mock.receive(id, n, "photo"),
    ["in-9", name] as const,
  );
  await push({ id: "in-9", state: "Complete", done: 5, total: 5 });

  const row = page.locator("section.transfer");
  const save = row.getByRole("button", { name: "Save", exact: true });
  await expect(save).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "section.transfer");
  for (const b of [
    save,
    row.getByRole("button", { name: `Remove ${name} from the list` }),
  ]) {
    const box = (await b.boundingBox())!;
    expect(box.width).toBeGreaterThanOrEqual(44);
    expect(box.height).toBeGreaterThanOrEqual(44);
  }

  // The remove question keeps its two buttons on screen and tappable.
  await row.getByRole("button", { name: `Remove ${name} from the list` }).click();
  const confirm = page.getByRole("button", { name: `Confirm remove ${name}` });
  await expect(confirm).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, '[role="group"]');
  for (const b of [confirm, page.getByRole("button", { name: "Keep", exact: true })]) {
    const box = (await b.boundingBox())!;
    expect(box.height).toBeGreaterThanOrEqual(44);
    expect(box.x).toBeGreaterThanOrEqual(0);
    expect(box.x + box.width).toBeLessThanOrEqual(320);
  }
  expect(errors).toEqual([]);
});

test("the Pair screen's idle, connecting, error and safety ID fit at 320px", async ({
  page,
}) => {
  // No saved computers, so the app opens on the Pair screen.
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(
    page.getByRole("heading", { name: "Connect a device" }),
  ).toBeVisible();
  type M = { answer(r: object | string): void };
  const answer = (r: object | string) =>
    page.evaluate(
      (x) => (window as unknown as { __mock: M }).__mock.answer(x),
      r,
    );
  const tall = async (...names: string[]) => {
    for (const name of names) {
      const box = (
        await page.getByRole("button", { name, exact: true }).boundingBox()
      )!;
      expect(box.height).toBeGreaterThanOrEqual(44);
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(320);
    }
  };

  // Idle.
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");

  // Connecting: the busy label and Stop connecting stay on screen.
  await page.getByLabel("Code").fill("4821 violet lantern moss");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(
    page.getByRole("button", { name: "Connecting…" }),
  ).toBeDisabled();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  await tall("Connecting…", "Stop connecting");

  // A long reason, with one unbroken run, wraps instead of widening the page.
  const reason = `That code did not work. ${"x".repeat(150)} ` +
    "Check the four groups on your computer and try again. ".repeat(4);
  await answer(reason);
  await expect(page.getByRole("alert")).toContainText("That code did not work.");
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  await expect(page.getByLabel("Code")).toHaveValue("4821 violet lantern moss");
  await tall("Connect");

  // The safety ID check: both answers are on screen and easy to tap.
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await answer({ id: "ab".repeat(32), name: LONG, route: "r-mac" });
  await expect(page.getByLabel("Safety ID")).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  await tall("They differ", "They match");
  expect(errors).toEqual([]);
});

test("a Recent row with a presence word and a button fits at 320px", async ({
  page,
}) => {
  // A saved send from an earlier visit: the row shows the file name, the
  // computer's presence word and "Choose again" (the phone no longer holds
  // the file). Nothing is sent and no socket opens.
  const NAME = "holiday-photos-final-version-2-with-a-long-name.jpg";
  await page.addInitScript(
    ([device, file]) => {
      if (localStorage.getItem("bloop.history") === null)
        localStorage.setItem(
          "bloop.history",
          JSON.stringify([
            {
              id: "old-2",
              at: Date.now() - 60_000,
              sending: true,
              device,
              name: "Windows PC",
              names: [file],
              count: 1,
              total: 5,
              state: "Complete",
            },
          ]),
        );
    },
    [DEVICES[1].id, NAME] as const,
  );
  const errors = await open(page);
  const recent = page.getByRole("region", { name: "Recent" });
  await expect(recent.getByText(NAME)).toBeVisible();
  const word = recent.locator("[data-presence]");
  await expect(word).toHaveCount(1);
  const again = recent.getByRole("button", { name: /^Choose .* again for Windows PC/ });
  await expect(again).toBeVisible();

  expect(await fits(page)).toBe(true);
  await insideScreen(page, '[aria-label="Recent"]');
  const box = (await again.boundingBox())!;
  expect(box.height).toBeGreaterThanOrEqual(44);
  expect(box.x + box.width).toBeLessThanOrEqual(320);
  const wordBox = (await word.boundingBox())!;
  expect(wordBox.x + wordBox.width).toBeLessThanOrEqual(320);
  // The file name keeps room to be read, not squeezed to a sliver.
  const nameBox = (await recent.getByText(NAME).boundingBox())!;
  expect(nameBox.width).toBeGreaterThanOrEqual(100);
  expect(errors).toEqual([]);
});

test("the device list with long names does not overflow at 1280px", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const errors = await open(page);
  const computers = page.getByRole("region", { name: "Devices" });
  await expect(computers.getByText("Alexandria's very long")).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, '[aria-label="Devices"]');
  await page.getByRole("button", { name: `More about ${LONG}` }).click();
  await page.getByRole("button", { name: `Rename ${LONG}` }).click();
  await expect(page.getByLabel("Name for this computer")).toHaveValue(LONG);
  expect(await fits(page)).toBe(true);
  await page.getByRole("button", { name: "Cancel rename" }).click();
  await page
    .getByRole("button", { name: `Disconnect ${LONG}`, exact: true })
    .click();
  await expect(
    page.getByRole("button", { name: `Confirm disconnect ${LONG}` }),
  ).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  expect(errors).toEqual([]);
});

test("with files chosen, the Send to list fits at 320px",async ({ page }) => {
  const errors = await open(page);
  await page.locator('input[type="file"]').setInputFiles([
    {
      name: "a-rather-long-holiday-photo-file-name-final.jpg",
      mimeType: "image/jpeg",
      buffer: Buffer.from("photo"),
    },
  ]);
  await expect(page.getByRole("heading", { name: "Send to" })).toBeVisible();
  expect(await fits(page)).toBe(true);
  await insideScreen(page, "main");
  expect(errors).toEqual([]);
});
