// Offline checks at 375px for "1 GB received does not hold 1 GB in memory".
// Without the private file storage worker, the receive store keeps files in
// memory only up to a cap, refuses beyond it with a reason the engine passes
// on, and lets go of a receive's share as soon as it fails or is canceled.
// With the worker (Chromium has it), nothing counts against that cap.
// mock-app.html runs the app's own Shell and receive store on a stand-in
// engine; the cap is lowered so no check moves hundreds of megabytes. No
// socket opens.
import { expect, test, type Page } from "@playwright/test";
import { discarded } from "../flow.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const REFUSED =
  "BloopStore: Too large for this browser to keep. Open Bloop from the Home Screen, or send fewer files at once.";

type Mock = {
  push(change: object): void;
  fill(id: string, file: number, name: string, pieces: number[]): Promise<string>;
  limit(bytes: number): void;
};

test.use({ viewport: { width: 375, height: 700 } });

async function open(page: Page, broken: boolean) {
  await page.addInitScript(
    ([mac, broken]) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
      if (!broken) return;
      // A browser without the storage worker: it fails on first use.
      class Broken {
        onmessage: unknown = null;
        onerror: ((e: Event) => void) | null = null;
        onmessageerror: unknown = null;
        postMessage() {
          setTimeout(() => this.onerror?.(new Event("error", { cancelable: true })), 0);
        }
        terminate() {}
      }
      Object.defineProperty(window, "Worker", { value: Broken });
    },
    [MAC, broken] as const,
  );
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
const fill = (page: Page, id: string, name: string, pieces: number[]) =>
  page.evaluate(
    ({ id, name, pieces }) =>
      (window as unknown as { __mock: Mock }).__mock.fill(id, 0, name, pieces),
    { id, name, pieces },
  );
const push = (page: Page, change: object) =>
  page.evaluate((c) => (window as unknown as { __mock: Mock }).__mock.push(c), change);

test("without file storage, memory is capped, refused plainly and released on failure or cancel", async ({
  page,
}) => {
  const errors = await open(page, true);
  await page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.limit(1000));

  // Within the cap: kept.
  expect(await fill(page, "in-a", "a.bin", [400, 400])).toBe("closed");
  // Past it, counted across transfers: refused with the reason the engine shows.
  expect(await fill(page, "in-b", "b.bin", [150, 150])).toBe(REFUSED);
  // The refused file's own share was let go at once.
  expect(await fill(page, "in-c", "c.bin", [150])).toBe("closed");
  expect(await fill(page, "in-x", "x.bin", [100])).toBe(REFUSED);

  // The engine reports the refusal; the row says why, with no Save.
  await push(page, {
    id: "in-b",
    state: "Request",
    from: MAC.id,
    files: [{ name: "b.bin", size: 300 }],
    total: 300,
  });
  await page
    .locator("section.panel", { hasText: "b.bin" })
    .getByRole("button", { name: "Accept" })
    .click();
  await push(page, { id: "in-b", state: "Receiving", done: 150, total: 300 });
  await push(page, { id: "in-b", state: "Failed", error: REFUSED.slice(12) });
  await expect(page.getByText(REFUSED.slice(12))).toBeVisible();
  await expect(page.getByRole("button", { name: "Save", exact: true })).toHaveCount(0);

  // A canceled receive leaves nothing behind: its 800 bytes are free again.
  await push(page, { id: "in-a", state: "Canceled", error: "MacBook canceled" });
  expect(await fill(page, "in-d", "d.bin", [800])).toBe("closed");
  // A failed one too.
  await push(page, { id: "in-c", state: "Failed", error: "Connection lost" });
  expect(await fill(page, "in-e", "e.bin", [150])).toBe("closed");
  expect(await fill(page, "in-y", "y.bin", [100])).toBe(REFUSED);

  expect(errors).toEqual([]);
});

test("only received transfers that ended without arriving are let go at once", () => {
  for (const state of ["Failed", "Canceled", "Declined", "Withdrawn"])
    expect(discarded({ id: "in-1", state })).toBe(true);
  // Kept: finished files wait for Save; Waiting resumes where it stopped.
  for (const state of ["Complete", "Waiting", "Receiving", "Request"])
    expect(discarded({ id: "in-1", state })).toBe(false);
  // Sends keep their files for Retry.
  expect(discarded({ id: "out-1", state: "Failed" })).toBe(false);
});

test("with file storage, received files never count against the memory cap", async ({
  page,
}) => {
  const errors = await open(page, false);
  await page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.limit(10));
  // Far past the cap, yet kept: it went to the private file storage.
  expect(await fill(page, "in-s", "s.bin", [4096, 4096, 4096])).toBe("closed");
  expect(await fill(page, "in-t", "t.bin", [4096])).toBe("closed");
  expect(errors).toEqual([]);
});
