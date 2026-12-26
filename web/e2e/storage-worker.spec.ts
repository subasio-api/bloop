// Offline check at 375px: if the browser cannot run the storage worker (blocked,
// or its file fails to load), receiving must still finish by keeping the file in
// memory, and Save must still work. Before the fix the worker's calls never
// settled, so a receive hung forever. mock-app.html runs the app's own Shell and
// receive store on a stand-in engine; the Worker constructor is replaced by one
// that fails on first use. No socket opens.
import { expect, test } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Mock = {
  push(change: object): void;
  receive(id: string, name: string, text: string): Promise<void>;
};

test.use({ viewport: { width: 375, height: 700 } });

test("a storage worker that cannot start falls back to memory and Save still works", async ({
  page,
}) => {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    const w = window as unknown as { __workers: number };
    w.__workers = 0;
    class Broken {
      onmessage: unknown = null;
      onerror: ((e: Event) => void) | null = null;
      onmessageerror: unknown = null;
      constructor() {
        w.__workers++;
      }
      postMessage() {
        setTimeout(() => this.onerror?.(new Event("error", { cancelable: true })), 0);
      }
      terminate() {}
    }
    Object.defineProperty(window, "Worker", { value: Broken });
    Object.defineProperty(navigator, "canShare", { value: undefined });
  }, MAC);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () => typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );

  await page.evaluate((c) => (window as unknown as { __mock: Mock }).__mock.push(c), {
    id: "in-1",
    state: "Request",
    from: MAC.id,
    files: [{ name: "photo.jpg", size: 5 }],
    total: 5,
  });
  const panel = page.locator("section.panel", { hasText: "photo.jpg" });
  await panel.getByRole("button", { name: "Accept" }).click();

  // Must settle on its own; a hang fails the check by timeout.
  await page.evaluate(
    () => (window as unknown as { __mock: Mock }).__mock.receive("in-1", "photo.jpg", "photo"),
  );
  expect(
    await page.evaluate(() => (window as unknown as { __workers: number }).__workers),
  ).toBeGreaterThan(0);

  await page.evaluate((c) => (window as unknown as { __mock: Mock }).__mock.push(c), {
    id: "in-1",
    state: "Complete",
    done: 5,
    total: 5,
  });
  const save = page.getByRole("button", { name: "Save", exact: true });
  await expect(save).toBeVisible();
  const [download] = await Promise.all([page.waitForEvent("download"), save.click()]);
  expect(download.suggestedFilename()).toBe("photo.jpg");
  expect(errors).toEqual([]);
});
