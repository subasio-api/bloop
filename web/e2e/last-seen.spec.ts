// Offline checks of the last-seen line on computer rows. WebSocket is replaced
// by one that never connects, so no socket opens and nothing is reached: the
// stored time is what the row shows, and an old entry without one says so.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const OLD = { id: "ab".repeat(32), name: "Old Mac", route: "r-old" };
const NEW = {
  id: "cd".repeat(32),
  name: "Office PC",
  route: "r-new",
  seen: Date.now() - 3 * 24 * 3600 * 1000,
};

async function open(page: Page, devices: unknown[]) {
  await page.addInitScript((list) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify(list));
    class Silent extends EventTarget {
      static CONNECTING = 0;
      static OPEN = 1;
      static CLOSING = 2;
      static CLOSED = 3;
      readyState = 0;
      binaryType = "blob";
      bufferedAmount = 0;
      onopen = null;
      onmessage = null;
      onclose = null;
      onerror = null;
      send() {}
      close() {
        this.readyState = 3;
      }
    }
    Object.defineProperty(window, "WebSocket", { value: Silent });
  }, devices);
  // The app may also reach other origins over HTTP, which the WebSocket
  // stand-in does not cover. Cut those off as if offline, so the run never
  // depends on the machine's network, and accept only that failure for them.
  const app = new URL(ORIGIN).origin;
  const blocked = new Set<string>();
  await page.route(
    (url) => /^(https?|wss?):$/.test(url.protocol) && url.origin !== app,
    (route) => {
      blocked.add(new URL(route.request().url()).origin);
      return route.abort("internetdisconnected");
    },
  );
  const crashes: string[] = [];
  page.on("pageerror", (e) => crashes.push(e.message));
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const text = m.text();
    let from = "";
    try {
      from = new URL(m.location().url).origin;
    } catch {
      // No address: not one of ours, so it counts.
    }
    if (
      text.includes("net::ERR_INTERNET_DISCONNECTED") &&
      from !== app &&
      blocked.has(from)
    )
      return;
    crashes.push(text);
  });
  await page.goto(ORIGIN);
  return crashes;
}

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`last seen shows a stored time and a fallback at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const crashes = await open(page, [OLD, NEW]);
    const computers = page.getByRole("region", { name: "Devices" });
    await expect(computers).toContainText("Old Mac");
    await expect(computers).toContainText("Office PC");
    // An entry saved before the time existed says so, and is not broken.
    const seen = page.locator(".seen");
    await page.getByRole("button", { name: "More about Old Mac" }).click();
    await expect(seen).toHaveText("Last seen: not yet");
    await page.getByRole("button", { name: "Back" }).click();
    // The stored time is shown as a day, since it is days old.
    const day = new Date(NEW.seen).toLocaleDateString(undefined, {
      day: "numeric",
      month: "short",
    });
    await page.getByRole("button", { name: "More about Office PC" }).click();
    await expect(seen).toHaveText(`Last seen ${day}`);
    await page.getByRole("button", { name: "Back" }).click();
    // Nothing spills sideways.
    const wide = await page.evaluate(
      () =>
        document.documentElement.scrollWidth >
        document.documentElement.clientWidth,
    );
    expect(wide).toBe(false);
    for (const row of await computers.locator(".device").all()) {
      const box = await row.boundingBox();
      expect(box!.x + box!.width).toBeLessThanOrEqual(width);
    }
    // Reading the list changes nothing stored.
    const stored = await page.evaluate(() =>
      JSON.parse(localStorage.getItem("bloop.devices")!),
    );
    expect(stored.find((d: { id: string }) => d.id === OLD.id).seen).toBe(
      undefined,
    );
    expect(crashes).toEqual([]);
  });
}
