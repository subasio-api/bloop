// Offline check at 375px: a picked file the browser cannot read (deleted, moved,
// still downloading from iCloud) is named in a calm notice and left out. Files
// picked with it stay listed and sendable, and the page stays usable. The stand-in
// engine in mock-app.html is used and no socket opens. Unreadability is simulated
// by making slice().arrayBuffer() reject for one file name.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

test.use({ viewport: { width: 375, height: 700 } });

async function open(page: Page) {
  await page.addInitScript((mac) => {
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    const slice = File.prototype.slice;
    File.prototype.slice = function (this: File, ...a: [number?, number?]) {
      if (this.name === "gone.mov")
        return {
          arrayBuffer: () => Promise.reject(new DOMException("gone", "NotFoundError")),
        } as unknown as Blob;
      return slice.apply(this, a);
    };
  }, MAC);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  return errors;
}

const noOverflow = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);

test("an unreadable file is named and left out; the other stays sendable", async ({
  page,
}) => {
  const errors = await open(page);
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
    { name: "gone.mov", mimeType: "video/quicktime", buffer: Buffer.from("video") },
  ]);
  await expect(page.locator("[data-notice]")).toHaveText(
    "gone.mov could not be read, so it was left out.",
  );
  await expect(page.getByRole("button", { name: "Leave out a.jpg" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Leave out gone.mov" })).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Send to MacBook" }).last(),
  ).toBeEnabled();
  expect(await noOverflow(page)).toBe(true);
  expect(errors).toEqual([]);
});

test("when nothing can be read the page offers Choose again", async ({
  page,
}) => {
  const errors = await open(page);
  await page.locator('input[type="file"]').setInputFiles([
    { name: "gone.mov", mimeType: "video/quicktime", buffer: Buffer.from("video") },
  ]);
  await expect(page.locator("[data-notice]")).toContainText("gone.mov could not be read");
  await expect(
    page.getByRole("button", { name: "Choose photos or files" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /^Send to/ })).toHaveCount(0);

  // A good file afterwards works and clears the old notice.
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  await expect(page.locator("[data-notice]")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Leave out a.jpg" })).toBeVisible();
  expect(await noOverflow(page)).toBe(true);
  expect(errors).toEqual([]);
});
