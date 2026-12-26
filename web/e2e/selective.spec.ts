// Offline check of selective accept through the real phone screens. mock-app.html
// runs the app's own Shell on a stand-in engine, so a request can be pushed in
// and the exact call the screens make on the engine can be read back. No
// socket opens: the stand-in has no relay and WebRTC is replaced by a stub.
// This does not show the real engine honouring the list, or its progress
// totals; that is the Rust side and needs real endpoints.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const FILES = ["red.txt", "green.txt", "blue.txt"].map((name) => ({
  name,
  size: 2_000_000,
}));

type Mock = { push(change: object): void; asked: string[] };
const asked = (page: Page) =>
  page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.asked);

async function open(page: Page) {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    // Never gather candidates or contact a STUN server.
    class NoPeer extends EventTarget {
      connectionState = "new";
      iceGatheringState = "new";
      createDataChannel() {
        return {};
      }
      createOffer() {
        return Promise.reject(new Error("no network in this check"));
      }
      close() {}
    }
    Object.defineProperty(window, "RTCPeerConnection", { value: NoPeer });
  }, MAC);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () => typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  return errors;
}

const request = (page: Page, id: string, files = FILES) =>
  page.evaluate(
    ([id, files, from]) =>
      (window as unknown as { __mock: Mock }).__mock.push({
        id,
        state: "Request",
        from,
        files,
        total: (files as { size: number }[]).reduce((n, f) => n + f.size, 0),
      }),
    [id, files, MAC.id] as const,
  );

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`unticking a file asks the engine for the rest, at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await request(page, "in-1");

    const panel = page.locator("section.panel", { hasText: "3 files" });
    await expect(panel.getByRole("heading")).toHaveText(
      "MacBook wants to send 3 files",
    );
    await panel.getByText("See files").click();
    await panel.getByRole("checkbox", { name: /green\.txt/ }).uncheck();
    await expect(panel.getByText("2 files chosen, 4.0 MB")).toBeVisible();
    await panel.getByRole("button", { name: "Accept" }).click();
    expect(await asked(page)).toEqual(["accept:in-1:Uint32Array[0,2]"]);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("leaving every box ticked takes the whole request", async ({ page }) => {
  const errors = await open(page);
  await request(page, "in-2");
  const panel = page.locator("section.panel", { hasText: "3 files" });
  await panel.getByRole("button", { name: "Accept" }).click();
  expect(await asked(page)).toEqual(["accept:in-2:all"]);
  expect(errors).toEqual([]);
});

test("Decline reaches the engine and unticked files are not asked for", async ({
  page,
}) => {
  const errors = await open(page);
  await request(page, "in-3");
  const panel = page.locator("section.panel", { hasText: "3 files" });
  await panel.getByText("See files").click();
  await panel.getByRole("checkbox", { name: /red\.txt/ }).uncheck();
  await panel.getByRole("checkbox", { name: /blue\.txt/ }).uncheck();
  await expect(panel.getByText("1 file chosen, 2.0 MB")).toBeVisible();
  await panel.getByRole("button", { name: "Decline" }).click();
  expect(await asked(page)).toEqual(["decline:in-3"]);
  expect(errors).toEqual([]);
});
