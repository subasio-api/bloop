// Offline check of the Pair screen's code field on a small phone: pasted
// codes with line breaks or padding, the keyboard's Go key, and overflow at
// 320px. Runs on the stand-in engine of mock-app.html; no socket opens.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;

const pairs = (page: Page) =>
  page.evaluate(
    () =>
      (
        window as unknown as {
          __mock: { pairs: { code: string; name: string }[] };
        }
      ).__mock.pairs,
  );

/** Fires a paste into the focused Code field, as a phone or desktop would. */
const paste = (page: Page, text: string) =>
  page.evaluate((t) => {
    const input = document.querySelector<HTMLInputElement>("input.code")!;
    input.focus();
    const data = new DataTransfer();
    data.setData("text/plain", t);
    input.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: data,
        bubbles: true,
        cancelable: true,
      }),
    );
  }, text);

async function open(page: Page, width = 375, height = 812) {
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
  return crashes;
}

test("a code pasted over several lines becomes one line, words intact", async ({
  page,
}) => {
  const crashes = await open(page);
  const code = page.getByLabel("Code");
  await paste(page, "  4821\nviolet\r\nlantern\tmoss \n");
  await expect(code).toHaveValue("4821 violet lantern moss");
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeEnabled();
  expect(crashes).toEqual([]);
});

test("a paste replaces the selection and keeps text around it", async ({
  page,
}) => {
  const crashes = await open(page);
  const code = page.getByLabel("Code");
  await code.fill("4821 XXXX moss");
  await code.evaluate((el: HTMLInputElement) => el.setSelectionRange(5, 9));
  await paste(page, "violet\nlantern");
  await expect(code).toHaveValue("4821 violet lantern moss");

  // Pasting only blank lines leaves nothing to connect with.
  await code.fill("");
  await paste(page, "\n \n");
  await expect(code).toHaveValue("");
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeDisabled();
  expect(crashes).toEqual([]);
});

test("a one-line paste is left to the browser, unchanged", async ({ page }) => {
  const crashes = await open(page);
  const code = page.getByLabel("Code");
  await code.fill("4821 ");
  await code.focus();
  await paste(page, "violet lantern moss");
  // The handler did not take over, so the synthetic event inserts nothing
  // and the typed text is untouched.
  await expect(code).toHaveValue("4821 ");
  expect(crashes).toEqual([]);
});

test("the keyboard's Go key connects once, and not while the code is blank", async ({
  page,
}) => {
  const crashes = await open(page);
  const code = page.getByLabel("Code");
  await code.focus();
  await page.keyboard.press("Enter");
  expect(await pairs(page)).toEqual([]);

  await code.fill("4821 violet lantern moss");
  await page.keyboard.press("Enter");
  await expect(
    page.getByRole("button", { name: "Connecting…" }),
  ).toBeDisabled();
  // Go again while waiting does not start a second pairing.
  await page.keyboard.press("Enter");
  expect((await pairs(page)).map((p) => p.code)).toEqual([
    "4821 violet lantern moss",
  ]);
  expect(crashes).toEqual([]);
});

test("the Connect screen fits a 320px phone with a very long code", async ({
  page,
}) => {
  const crashes = await open(page, 320, 568);
  const fits = () =>
    page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  expect(await fits()).toBe(true);
  await page.getByLabel("Code").fill("violet".repeat(40));
  expect(await fits()).toBe(true);
  await page.getByLabel("This phone's name").fill("W".repeat(50));
  expect(await fits()).toBe(true);
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeVisible();
  expect(crashes).toEqual([]);
});
