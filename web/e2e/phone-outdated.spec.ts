// Offline check of the phone's screens when a computer runs an outdated
// Bloop. mock-app.html runs the app's own Shell on a stand-in engine; the
// check pushes in what the engine reports (crates/phone: `receive::handle`
// turns such an offer away before asking, `send::run` refuses to send) and
// reads the screens. No socket opens, so this shows the screens' reaction,
// not the real engine judging a real computer's release.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
// `protocol::outdated_peer`, word for word.
const WHY =
  "That computer runs Bloop 0.4.1. Update Bloop there to 0.4.2 or newer, then try again. Nothing was transferred or changed.";

type Mock = {
  push(change: object): void;
  asked: string[];
  sent: string[];
  sends: { route: string; names: string[]; message: string }[];
};
const mock = <K extends "asked" | "sent" | "sends">(page: Page, key: K) =>
  page.evaluate(
    (k) => (window as unknown as { __mock: Record<string, unknown> }).__mock[k],
    key,
  ) as Promise<Mock[K]>;
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );

async function open(page: Page) {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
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

const overflows = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > innerWidth);

for (const [name, width, height] of [
  ["narrow", 320, 640],
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`an outdated computer's files are turned away with the reason at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    // The engine never asks: the first word about this transfer is its end.
    await push(page, {
      id: `in-${MAC.id}-1`,
      state: "Failed",
      from: MAC.id,
      files: [{ name: "plan.pdf", size: 2000 }],
      error: WHY,
      outdated: true,
    });
    await expect(page.getByText(WHY)).toBeVisible();
    await expect(page.getByText(/wants to send/)).toHaveCount(0);
    await expect(page.getByRole("button", { name: /^Accept/ })).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);
    // A received transfer is never retried from the phone.
    await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
    // Nothing moves, so no keep-open cue or wake lock is asked for.
    await expect(page.locator(".hint[role=status]")).toHaveCount(0);
    const remove = page.getByRole("button", {
      name: "Remove plan.pdf from the list",
    });
    await expect(remove).toBeVisible();
    const box = (await remove.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(width);
    expect(await overflows(page)).toBe(false);
    // Nothing was asked of the engine on the phone's side.
    expect(await mock(page, "asked")).toEqual([]);
    expect(errors).toEqual([]);
  });
}

test("a send refused for an outdated computer can be tried again after updating it", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  await expect.poll(async () => (await mock(page, "sent")).length).toBe(1);
  const first = (await mock(page, "sent"))[0];

  await push(page, { id: first, state: "Failed", error: WHY, outdated: true });
  await expect(page.getByText(WHY)).toBeVisible();
  await expect(page.locator(".hint[role=status]")).toHaveCount(0);
  // The engine lets go of what it heard with the refusal, so once the
  // computer is updated the same files go again.
  await page.getByRole("button", { name: "Retry" }).click();
  await expect.poll(async () => (await mock(page, "sends")).length).toBe(2);
  const sends = await mock(page, "sends");
  expect(sends[1]).toEqual(sends[0]);
  await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
  expect(await overflows(page)).toBe(false);
  expect(errors).toEqual([]);
});
