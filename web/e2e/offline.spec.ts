// Offline check of the "no network" state on the Pair and main screens. The
// browser context is switched offline and back; the notice must appear and
// clear, block nothing, and cause no console errors. mock-app.html runs the
// app's own Shell on a stand-in engine, so no socket opens.
import { expect, test } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`the Pair screen says when the phone is offline, at ${name} width`, async ({
    page,
    context,
  }) => {
    const crashes: string[] = [];
    page.on("pageerror", (e) => crashes.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") crashes.push(m.text());
    });
    await page.setViewportSize({ width, height });
    await page.goto(PAGE);
    await expect(
      page.getByRole("heading", { name: "Connect your computer" }),
    ).toBeVisible();
    const notice = page.getByText("This phone is offline.");
    await expect(notice).toHaveCount(0);

    await context.setOffline(true);
    await expect(notice).toBeVisible();
    // Nothing is blocked: the code can still be typed.
    await page.getByLabel("Code").fill("4821 violet lantern moss");
    await expect(
      page.getByRole("button", { name: "Connect", exact: true }),
    ).toBeEnabled();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);

    await context.setOffline(false);
    await expect(notice).toHaveCount(0);
    expect(crashes).toEqual([]);
  });
}

test("the main screen says when the phone is offline and clears when back", async ({
  page,
  context,
}) => {
  const crashes: string[] = [];
  page.on("pageerror", (e) => crashes.push(e.message));
  await page.setViewportSize({ width: 375, height: 812 });
  await page.addInitScript((mac) => {
    localStorage.setItem("bloop.devices", JSON.stringify([mac]));
  }, MAC);
  await page.goto(PAGE);
  await expect(
    page.getByRole("button", { name: "Choose photos or files" }),
  ).toBeVisible();
  const notice = page.getByText("This phone is offline.");
  await expect(notice).toHaveCount(0);

  const row = page.getByRole("region", { name: "Computers" });
  await expect(row).not.toContainText("Offline. Waiting for the network.");

  await context.setOffline(true);
  await expect(notice).toBeVisible();
  // The computer's row says why it cannot be reached, not "not found".
  await expect(row).toContainText("Offline. Waiting for the network.");
  await expect(
    page.getByRole("button", { name: "Choose photos or files" }),
  ).toBeEnabled();

  await context.setOffline(false);
  await expect(notice).toHaveCount(0);
  await expect(row).not.toContainText("Offline. Waiting for the network.");
  expect(crashes).toEqual([]);
});
