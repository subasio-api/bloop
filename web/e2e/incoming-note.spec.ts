// Offline check that a note sent with a transfer shows on the incoming request
// in the app's own screens. mock-app.html runs the real Shell on a stand-in
// engine and the check pushes a request in by hand. No socket opens. This shows
// the screens display the note as plain text; it does not show the real engine
// decrypting a note off the wire.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const FILE = { name: "photo.jpg", size: 5 };
// Markup and a very long unbroken word: both must stay inert and inside the screen.
const NOTE = `Missing slide 4 <img src=x onerror="window.__pwned=1"> ${"w".repeat(300)}`;

type Mock = { push(change: object): void };
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`the sender's note shows on the incoming request at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    await page.addInitScript((mac) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    }, MAC);
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    await page.goto(PAGE);
    await page.waitForFunction(
      () =>
        typeof (window as unknown as { __mock: Mock }).__mock.push ===
        "function",
    );

    // A request with no note shows no quote.
    await push(page, {
      id: "in-0",
      state: "Request",
      from: MAC.id,
      files: [FILE],
      total: FILE.size,
    });
    const plain = page.locator("section.panel", { hasText: FILE.name });
    await expect(plain.getByRole("heading")).toBeVisible();
    await expect(plain.locator("blockquote")).toHaveCount(0);

    await push(page, {
      id: "in-1",
      state: "Request",
      from: MAC.id,
      files: [{ name: "slides.pdf", size: 9 }],
      total: 9,
      message: NOTE,
    });
    const panel = page.locator("section.panel", { hasText: "slides.pdf" });
    const quote = panel.locator("blockquote");
    await expect(quote).toHaveText(NOTE);
    // The note is text, never markup.
    await expect(quote.locator("img")).toHaveCount(0);
    expect(
      await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned),
    ).toBeUndefined();

    // Long words wrap instead of pushing the page sideways.
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}
