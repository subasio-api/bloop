// The phone's five places, and connecting two phones: every feature can be
// found, says what it is for, and Settings says which version this is. The
// app's own screens on a stand-in engine; nothing is sent.
import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
/* eslint-disable @typescript-eslint/no-explicit-any */
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const MIA = {
  id: "cd".repeat(32),
  name: "Mia’s iPhone",
  route: "r-mia",
  phone: true,
};
const { version } = JSON.parse(
  readFileSync(
    new URL("../../src-tauri/tauri.conf.json", import.meta.url),
    "utf8",
  ),
);
const mock = (page: Page, run: (m: any) => unknown) =>
  page.evaluate(`(${run.toString()})(window.__mock)`) as Promise<any>;
const tab = (page: Page, name: string) =>
  page.locator(`[data-tab="${name}"]`).click();

async function open(page: Page, devices: object[], width = 375) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.setViewportSize({ width, height: 700 });
  await page.addInitScript((devices) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify(devices));
  }, devices);
  await page.goto(new URL("mock-app.html", ORIGIN).href);
  return errors;
}

for (const width of [320, 375])
  test(`every place is one tap away and explains itself, at ${width}`, async ({
    page,
  }) => {
    const errors = await open(page, [MAC, MIA], width);
    const nav = page.getByRole("navigation");
    await expect(nav.getByRole("button")).toHaveText([
      "Send",
      "Messages",
      "Calls",
      "Reach",
      "Settings",
    ]);
    for (const name of ["Messages", "Calls", "Reach"]) {
      await nav.getByRole("button", { name }).click();
      await expect(page.getByRole("heading", { level: 1 })).toHaveText(name);
      await expect(page.getByRole("listitem")).toHaveCount(3);
      await page.getByRole("button", { name: `Turn on ${name}` }).click();
      await expect(
        page.getByRole("button", { name: `Turn on ${name}` }),
      ).toHaveCount(0);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      for (const b of await nav.getByRole("button").all())
        expect((await b.boundingBox())!.height).toBeGreaterThanOrEqual(44);
    }
    // Only a computer can be called or looked after.
    await tab(page, "calls");
    await expect(page.getByRole("button", { name: /^Call / })).toHaveCount(1);
    await tab(page, "reach");
    await expect(page.getByRole("button", { name: /^Reach / })).toHaveCount(1);
    expect(errors).toEqual([]);
  });

test("Settings has every switch, and says the version and build", async ({
  page,
}) => {
  const errors = await open(page, [MAC]);
  await tab(page, "settings");
  for (const name of ["Messages", "Calls", "Reach"])
    await expect(
      page.getByRole("switch", { name, exact: true }),
    ).not.toBeChecked();
  await expect(page.locator("[data-version]")).toHaveText(
    new RegExp(`^${version.replaceAll(".", "\\.")}( \\([0-9a-f]{7,}\\+?\\))?$`),
  );
  await expect(page.locator("[data-about]")).toContainText(
    "5555 5555 5555 5555",
  );
  expect(errors).toEqual([]);
});

test("a phone shows a code, and saves the other one once the IDs match", async ({
  page,
}) => {
  const errors = await open(page, []);
  await page.getByRole("button", { name: "Show a code" }).click();
  await expect(page.getByLabel("Your code")).toHaveText(
    "4821 violet lantern moss",
  );
  // What the other phone shows later is this one's.
  await expect(page.locator("[data-own]")).toHaveText("5555 5555 5555 5555");
  await page.evaluate((d) => (window as any).__mock.joined(d), MIA);
  await expect(page.getByRole("heading")).toHaveText("Check this is your phone");
  await expect(page.getByLabel("Safety ID")).toHaveText("5555 5555 5555 5555");
  const kept = () =>
    page.evaluate(() => JSON.parse(localStorage.getItem("bloop.devices")!));
  expect(await kept()).toEqual([]);
  await page.getByRole("button", { name: "They match" }).click();
  expect(await kept()).toMatchObject([{ id: MIA.id, phone: true }]);
  // It is a device like any other: files and text go to it.
  await page
    .locator('input[type="file"]')
    .setInputFiles([
      { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("x") },
    ]);
  await page.getByRole("button", { name: "Send to Mia’s iPhone" }).last().click();
  expect(await mock(page, (m) => m.sends)).toEqual([
    { route: "r-mia", names: ["a.jpg"], message: "" },
  ]);
  expect(errors).toEqual([]);
});

test("a code ends when its page is left, and a new one can be made", async ({
  page,
}) => {
  await open(page, [MAC]);
  await page.getByRole("button", { name: "Connect a device" }).click();
  await page.getByRole("button", { name: "Show a code" }).click();
  await expect(page.getByLabel("Your code")).toBeVisible();
  await page.evaluate(() =>
    (window as any).__mock.joined("That code ran out. Make a new one."),
  );
  await expect(page.getByRole("alert")).toHaveText(
    "That code ran out. Make a new one.",
  );
  await page.getByRole("button", { name: "Make a new code" }).click();
  await expect(page.getByLabel("Your code")).toBeVisible();
  const before = await mock(page, (m) => m.hidden);
  await page.getByRole("button", { name: "Back" }).click();
  expect(await mock(page, (m) => m.hidden)).toBe(before + 1);
  await expect(
    page.getByRole("button", { name: "Choose photos or files" }),
  ).toBeVisible();
});

test("a request is answered from any place", async ({ page }) => {
  await open(page, [MIA]);
  await tab(page, "settings");
  await page.evaluate(
    (from) =>
      (window as any).__mock.push({
        id: "in-1",
        state: "Request",
        from,
        files: [{ name: "beach.jpg", size: 9 }],
        total: 9,
      }),
    MIA.id,
  );
  await page.getByRole("button", { name: "Accept" }).click();
  expect(await mock(page, (m) => m.asked)).toContain("accept:in-1:all");
});
