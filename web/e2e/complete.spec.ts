// Offline check that a send which finishes lets go of the screen-on cue and the
// wake lock. mock-app.html runs the app's own Shell on a stand-in engine; the
// check pushes the progress and the end of the send in by hand. No socket
// opens. This shows the screens' reaction to Complete, not the real engine
// reaching it: that needs real endpoints.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Mock = { push(change: object): void; asked: string[]; sent: string[] };
type Locks = { open: number; asked: number };
const locks = (page: Page) =>
  page.evaluate(() => (window as unknown as { __locks: Locks }).__locks);

async function open(page: Page) {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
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

const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`a send that completes releases the wake lock and the cue at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await page.locator('input[type="file"]').setInputFiles([
      { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
    ]);
    await page.getByRole("button", { name: "Send to MacBook" }).last().click();

    const cue = page.locator(".hint[role=status]");
    await expect(cue).toHaveAttribute("data-screen", "on");
    await expect.poll(async () => (await locks(page)).open).toBe(1);

    const id = await page.evaluate(
      () => (window as unknown as { __mock: Mock }).__mock.sent[0],
    );
    expect(id).toMatch(/^out-/);
    await push(page, { id, state: "Sending", done: 2, total: 5 });
    // Still moving: the lock and cue stay.
    await expect(cue).toHaveAttribute("data-screen", "on");
    expect((await locks(page)).open).toBe(1);

    await push(page, { id, state: "Complete", done: 5, total: 5 });
    await expect(page.getByText("Sent to MacBook")).toBeVisible();
    await expect(cue).toHaveCount(0);
    await expect.poll(async () => (await locks(page)).open).toBe(0);
    // One lock was taken for the whole send, not one per progress change.
    expect((await locks(page)).asked).toBe(1);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}
