// Offline check of what the screen-on cue says when the browser takes the wake
// lock away mid-send (the phone is locked or the app is switched out) and
// what happens when the person comes back. mock-app.html runs the app's own
// Shell on a stand-in engine. No socket opens. It shows the screens' reaction,
// not iOS Safari's real behavior: that needs a real iPhone.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Mock = { push(change: object): void; sent: string[] };
type Locks = {
  open: number;
  asked: number;
  hidden: boolean;
  live: EventTarget[];
};
const locks = (page: Page) =>
  page.evaluate(() => {
    const l = (window as unknown as { __locks: Locks }).__locks;
    return { open: l.open, asked: l.asked };
  });

test("a lock the browser takes away turns the cue to the manual wording and comes back with the page", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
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
    w.__locks = { open: 0, asked: 0, hidden: false, live: [] };
    Object.defineProperty(document, "hidden", {
      configurable: true,
      get: () => w.__locks.hidden,
    });
    Object.defineProperty(navigator, "wakeLock", {
      value: {
        request: async () => {
          w.__locks.asked++;
          w.__locks.open++;
          const target = new EventTarget();
          w.__locks.live.push(target);
          return Object.assign(target, {
            released: false,
            type: "screen",
            release: async () => {
              // Letting go twice must not count twice.
              const i = w.__locks.live.indexOf(target);
              if (i < 0) return;
              w.__locks.live.splice(i, 1);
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

  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  const cue = page.locator(".hint[role=status]");
  await expect(cue).toHaveAttribute("data-screen", "on");
  await expect(cue).toContainText("Your screen will stay on");

  // The page is hidden and the browser drops the lock.
  await page.evaluate(() => {
    const l = (window as unknown as { __locks: Locks }).__locks;
    l.hidden = true;
    for (const t of [...l.live]) {
      l.live.splice(l.live.indexOf(t), 1);
      l.open--;
      t.dispatchEvent(new Event("release"));
    }
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect(cue).toHaveAttribute("data-screen", "manual");
  await expect(cue).toContainText("Keep Bloop open and your screen on");
  expect((await locks(page)).open).toBe(0);
  // Hidden pages ask for nothing.
  expect((await locks(page)).asked).toBe(1);

  // The person returns: the lock is taken again, once.
  await page.evaluate(() => {
    (window as unknown as { __locks: Locks }).__locks.hidden = false;
    document.dispatchEvent(new Event("visibilitychange"));
  });
  await expect(cue).toHaveAttribute("data-screen", "on");
  await expect.poll(async () => (await locks(page)).open).toBe(1);
  expect((await locks(page)).asked).toBe(2);

  // Finishing lets go of it.
  const id = await page.evaluate(
    () => (window as unknown as { __mock: Mock }).__mock.sent[0],
  );
  await page.evaluate(
    (i) =>
      (window as unknown as { __mock: Mock }).__mock.push({
        id: i,
        state: "Complete",
        done: 5,
        total: 5,
      }),
    id,
  );
  await expect(cue).toHaveCount(0);
  await expect.poll(async () => (await locks(page)).open).toBe(0);
  expect(errors).toEqual([]);
});
