// Offline check of cancel and retry on the send screen. mock-app.html runs the
// app's own Shell on a stand-in engine; the check pushes the end of each send
// in by hand and reads what the screens asked of the engine. No socket opens.
// This shows the screens' reaction to Failed and Canceled, not the real engine
// producing them.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Mock = {
  push(change: object): void;
  asked: string[];
  sent: string[];
  sends: { route: string; names: string[]; message: string }[];
};
type Locks = { open: number; asked: number };
const mock = <K extends "asked" | "sent" | "sends">(page: Page, key: K) =>
  page.evaluate(
    (k) => (window as unknown as { __mock: Record<string, unknown> }).__mock[k],
    key,
  ) as Promise<Mock[K]>;
const locks = (page: Page) =>
  page.evaluate(() => (window as unknown as { __locks: Locks }).__locks);
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );

async function open(page: Page) {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    const w = window as unknown as { __locks: Locks };
    w.__locks = { open: 0, asked: 0 };
    Object.defineProperty(navigator, "wakeLock", {
      value: {
        request: async () => {
          w.__locks.asked++;
          w.__locks.open++;
          const target = new EventTarget();
          return Object.assign(target, {
            released: false,
            type: "screen",
            release: async () => {
              w.__locks.open--;
              target.dispatchEvent(new Event("release"));
            },
          });
        },
      },
    });
  }, MAC);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  return errors;
}

async function start(page: Page) {
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  await page.getByLabel("Message (optional)").fill("for you");
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
}

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`a failed send offers Retry that repeats it once at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await start(page);
    await expect.poll(async () => (await locks(page)).open).toBe(1);
    const first = (await mock(page, "sent"))[0];

    await push(page, { id: first, state: "Failed", error: "Connection lost" });
    await expect(page.getByText("Connection lost")).toBeVisible();
    await expect(page.locator(".hint[role=status]")).toHaveCount(0);
    await expect.poll(async () => (await locks(page)).open).toBe(0);

    await page.getByRole("button", { name: "Retry" }).click();
    // The failed row is replaced, not duplicated, and the cue returns.
    await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
    await expect(page.locator(".hint[role=status]")).toBeVisible();
    await expect.poll(async () => (await locks(page)).open).toBe(1);
    await expect(
      page.getByRole("button", { name: /^Cancel a\.jpg/ }),
    ).toHaveCount(1);

    const sends = await mock(page, "sends");
    const ids = await mock(page, "sent");
    expect(sends).toHaveLength(2);
    expect(sends[1]).toEqual(sends[0]);
    expect(sends[1].message).toBe("for you");
    expect(ids[1]).not.toBe(first);
    expect(ids[1]).toMatch(/^out-/);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("a failed send with a long message keeps Retry on screen at 320 px", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  const errors = await open(page);
  await start(page);
  const id = (await mock(page, "sent"))[0];
  await push(page, {
    id,
    state: "Failed",
    error: "Connection lost while talking to a computer that went to sleep",
  });
  const retry = page.getByRole("button", { name: "Retry" });
  await expect(retry).toBeVisible();
  const box = (await retry.boundingBox())!;
  expect(box.x).toBeGreaterThanOrEqual(0);
  expect(box.x + box.width).toBeLessThanOrEqual(320);
  const cancel = page.getByRole("button", { name: /^Remove a\.jpg/ });
  const x = (await cancel.boundingBox())!;
  expect(x.x + x.width).toBeLessThanOrEqual(320);
  expect(
    await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),
  ).toBe(false);
  expect(errors).toEqual([]);
});

test("canceling asks the engine, and a canceled send can be retried", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await start(page);
  const id = (await mock(page, "sent"))[0];

  await page.getByRole("button", { name: /^Cancel a\.jpg/ }).click();
  expect(await mock(page, "asked")).toContain(`cancel:${id}`);

  // The engine confirms the end.
  await push(page, { id, state: "Canceled" });
  await expect(page.getByText("Canceled", { exact: true })).toBeVisible();
  await expect(page.locator(".hint[role=status]")).toHaveCount(0);
  await expect.poll(async () => (await locks(page)).open).toBe(0);

  await page.getByRole("button", { name: "Retry" }).click();
  await expect.poll(async () => (await mock(page, "sends")).length).toBe(2);
  expect(errors).toEqual([]);
});

test("a declined send cannot be retried, only removed", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await start(page);
  const id = (await mock(page, "sent"))[0];
  await push(page, { id, state: "Declined" });
  await expect(page.getByText("MacBook declined")).toBeVisible();
  await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
  await page.getByRole("button", { name: /^Remove a\.jpg/ }).click();
  // The live row is gone; the declined send stays in Recent, by design.
  await expect(page.locator("section.transfer")).toHaveCount(0);
  await expect(
    page.getByRole("region", { name: "Recent" }).getByText(/^MacBook declined · /),
  ).toBeVisible();
  expect(errors).toEqual([]);
});
