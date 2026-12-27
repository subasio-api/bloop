// The phone's "Send a note" form on each saved computer. mock-app.html runs
// the app's own Shell on a stand-in engine that records what the page handed
// it, so the route and the exact text are checked. No socket opens: this
// proves the screens and the rules, not a note crossing a real network.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const PC = { id: "cd".repeat(32), name: "Office PC", route: "r-pc" };

type Mock = {
  notes: { route: string; text: string }[];
  refuse: string;
};

async function open(page: Page) {
  await page.addInitScript(
    ({ devices }) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify(devices));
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
    },
    { devices: [MAC, PC] },
  );
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () => Array.isArray((window as unknown as { __mock: Mock }).__mock?.notes),
  );
  return errors;
}
const notes = (page: Page) =>
  page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.notes);
const noSideways = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > innerWidth);

for (const [label, width, height] of [
  ["320", 320, 640],
  ["375", 375, 812],
  ["1280", 1280, 800],
] as const) {
  test(`a quick note goes to the chosen computer at ${label} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await page.getByRole("button", { name: "More about MacBook" }).click();
    const toggle = page.getByRole("button", { name: "Send a note to MacBook" });
    await expect(toggle).toBeVisible();
    await toggle.click();
    // Only one form is open, for the computer chosen.
    await expect(page.getByRole("textbox", { name: "Note to Office PC" })).toHaveCount(0);
    const box = page.getByRole("textbox", { name: "Note to MacBook" });
    await expect(box).toBeVisible();

    // Nothing is sent for empty text, and the page says why.
    await page.getByRole("button", { name: "Send note" }).click();
    await expect(page.getByRole("alert")).toHaveText("Write something first.");
    expect(await notes(page)).toEqual([]);

    // Too long is held back, never cut short.
    await box.fill("x".repeat(501));
    await page.getByRole("button", { name: "Send note" }).click();
    await expect(page.getByRole("alert")).toContainText("under 500");
    expect(await notes(page)).toEqual([]);

    // Trimmed text goes once, to that computer's route; markup stays text.
    await box.fill("  <b>On my way</b>  ");
    await page.getByRole("button", { name: "Send note" }).click();
    await expect(page.getByRole("status").filter({ hasText: "Sent." })).toBeVisible();
    expect(await notes(page)).toEqual([
      { route: MAC.route, text: "<b>On my way</b>" },
    ]);
    await expect(box).toHaveValue("");
    await expect(page.locator(".note-box b")).toHaveCount(0);

    // Nothing the note said is kept on this phone.
    const stored = await page.evaluate(() => JSON.stringify({ ...localStorage }));
    expect(stored).not.toContain("On my way");

    // The form closes, and a second computer has its own.
    await page.getByRole("button", { name: "Close note" }).click();
    await expect(box).toHaveCount(0);
    await page.getByRole("button", { name: "Back" }).click();
    await page.getByRole("button", { name: "More about Office PC" }).click();
    await page.getByRole("button", { name: "Send a note to Office PC" }).click();
    await page.getByRole("textbox", { name: "Note to Office PC" }).fill("Hi");
    await page.getByRole("button", { name: "Send note" }).click();
    await expect(page.getByRole("status").filter({ hasText: "Sent." })).toBeVisible();
    expect((await notes(page)).at(-1)).toEqual({ route: PC.route, text: "Hi" });

    expect(await noSideways(page)).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("a refused note keeps the text and shows the reason", async ({ page }) => {
  await page.setViewportSize({ width: 320, height: 640 });
  const errors = await open(page);
  await page.evaluate(() => {
    (window as unknown as { __mock: Mock }).__mock.refuse = "Not delivered. Try again.";
  });
  await page.getByRole("button", { name: "More about MacBook" }).click();
  await page.getByRole("button", { name: "Send a note to MacBook" }).click();
  const box = page.getByRole("textbox", { name: "Note to MacBook" });
  await box.fill("Missing slide 4");
  await page.getByRole("button", { name: "Send note" }).click();
  await expect(page.getByRole("alert")).toHaveText("Not delivered. Try again.");
  await expect(box).toHaveValue("Missing slide 4");
  expect(await notes(page)).toEqual([]);
  // Escape closes the form.
  await box.press("Escape");
  await expect(box).toHaveCount(0);
  expect(await noSideways(page)).toBe(false);
  expect(errors.filter((e) => !e.includes("Not delivered"))).toEqual([]);
});
