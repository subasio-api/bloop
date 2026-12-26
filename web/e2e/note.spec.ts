// Offline check that the Send screen's optional short note reaches the engine.
// mock-app.html runs the app's own Shell on a stand-in engine that records what
// each send was handed. No socket opens. This shows the screens pass the note
// on, not that the real engine encrypts or delivers it: that needs real
// endpoints.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Sent = { route: string; names: string[]; message: string };
type Mock = { push(change: object): void; sends: Sent[] };
const sends = (page: Page) =>
  page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.sends);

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

const pick = (page: Page) =>
  page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`the optional note reaches the engine with the files at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await pick(page);
    const field = page.getByLabel("Message (optional)");
    await expect(field).toHaveAttribute("maxlength", "1000");
    await field.fill("Missing slide 4 is in here");
    await page.getByRole("button", { name: "Send to MacBook" }).last().click();

    await expect.poll(async () => (await sends(page)).length).toBe(1);
    expect(await sends(page)).toEqual([
      {
        route: MAC.route,
        names: ["a.jpg"],
        message: "Missing slide 4 is in here",
      },
    ]);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });

  test(`a send with no note hands the engine an empty one at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await pick(page);
    await page.getByRole("button", { name: "Send to MacBook" }).last().click();

    await expect.poll(async () => (await sends(page)).length).toBe(1);
    expect((await sends(page))[0].message).toBe("");
    expect(errors).toEqual([]);
  });
}
