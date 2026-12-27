// Offline checks of the phone's read-only view of who a saved computer is.
// mock-app.html runs the app's own Shell on a stand-in engine; no socket opens
// and nothing is paired for real. This proves what the phone says and that it
// changes no trust; it does not prove the computer's People settings.
import { expect, test } from "@playwright/test";
import { standing } from "../people.ts";
import { safety } from "../flow.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab12".repeat(16), name: "MacBook", route: "r-mac" };
const PC = {
  id: "cd34".repeat(16),
  name: "Office PC with a rather long name indeed",
  route: "r-pc",
};

test("a saved computer is described as the person's own device", () => {
  const s = standing(MAC.id);
  expect(s.tier).toBe(2);
  expect(s.label).toBe("Your device");
  expect(s.code).toBe(safety(MAC.id));
  expect(s.code).toBe("AB12 AB12 AB12 AB12");
  // Nothing is claimed that the phone cannot know.
  expect(s.detail).not.toMatch(/trusted friend|auto|hold/i);
});

for (const [width, height] of [
  [320, 640],
  [375, 812],
  [1280, 800],
] as const) {
  test(`saved computers show their standing at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.addInitScript(
      ([a, b]) => {
        if (localStorage.getItem("bloop.devices") === null)
          localStorage.setItem("bloop.devices", JSON.stringify([a, b]));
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
      [MAC, PC],
    );
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    await page.goto(PAGE);

    // Each says so on its own page, inside the screen even beside a long name.
    for (const [d, code] of [
      [MAC, "AB12 AB12 AB12 AB12"],
      [PC, "CD34 CD34 CD34 CD34"],
    ] as const) {
      await page.getByRole("button", { name: `More about ${d.name}` }).click();
      const line = page.locator(".trust");
      await expect(line).toHaveText(`Your device · Code ${code}`);
      const box = (await line.boundingBox())!;
      expect(box.x).toBeGreaterThanOrEqual(0);
      expect(box.x + box.width).toBeLessThanOrEqual(width);
      await page.getByRole("button", { name: "Back" }).click();
    }
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),
    ).toBe(false);

    // Read-only: looking changes nothing that is stored.
    const saved = await page.evaluate(
      () =>
        JSON.parse(localStorage.getItem("bloop.devices")!) as {
          id: string;
          name: string;
        }[],
    );
    expect(saved.map((d) => [d.id, d.name])).toEqual([
      [MAC.id, MAC.name],
      [PC.id, PC.name],
    ]);
    expect(errors).toEqual([]);
  });
}
