// Offline check of the Pair screen: code entry, the safety ID the person
// compares with the computer, and the error and "they differ" paths.
// mock-app.html runs the app's own Shell on a stand-in engine whose `pair`
// waits for the check to answer, so no socket opens. This proves what the
// screens do with an answer, not the real handshake: the real-engine pairing
// and the desktop showing the same four groups stay open.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

const answer = (page: Page, reply: object | string) =>
  page.evaluate(
    (r) =>
      (
        window as unknown as { __mock: { answer(r: object | string): void } }
      ).__mock.answer(r),
    reply,
  );
const pairs = (page: Page) =>
  page.evaluate(
    () =>
      (
        window as unknown as {
          __mock: { pairs: { code: string; name: string }[] };
        }
      ).__mock.pairs,
  );
const kept = (page: Page) =>
  page.evaluate(() =>
    JSON.parse(localStorage.getItem("bloop.devices") ?? "[]"),
  ) as Promise<{ id: string }[]>;

async function open(page: Page) {
  const crashes: string[] = [];
  page.on("pageerror", (e) => crashes.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") crashes.push(m.text());
  });
  await page.goto(PAGE);
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  return crashes;
}

const submit = async (page: Page, code: string) => {
  await page.getByLabel("Code").fill(code);
  await page.getByRole("button", { name: "Connect", exact: true }).click();
};

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`pairing asks for a safety ID match, then saves, at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const crashes = await open(page);
    const go = page.getByRole("button", { name: "Connect", exact: true });
    await expect(go).toBeDisabled();
    await page.getByLabel("This phone's name").fill("Test phone");
    await submit(page, "4821 violet lantern moss");

    // Waiting for the computer: no double submit.
    await expect(page.getByRole("button", { name: "Connecting…" })).toBeDisabled();
    expect(await pairs(page)).toEqual([
      { code: "4821 violet lantern moss", name: "Test phone" },
    ]);

    await answer(page, MAC);
    await expect(
      page.getByRole("heading", { name: "Check this is your computer" }),
    ).toBeVisible();
    await expect(page.getByLabel("Safety ID")).toHaveText(
      "ABAB ABAB ABAB ABAB",
    );
    await expect(page.getByText("MacBook")).toBeVisible();
    // Nothing is saved until the person says the groups match.
    expect(await kept(page)).toEqual([]);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);

    await page.getByRole("button", { name: "They match" }).click();
    await expect(
      page.getByRole("button", { name: "Choose photos or files" }),
    ).toBeVisible();
    expect((await kept(page)).map((d) => d.id)).toEqual([MAC.id]);
    expect(crashes).toEqual([]);
  });
}

test("the steps name the computer's real button and where the safety ID is", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await open(page);
  // The desktop's entry for phones is "Connect a phone"; it shows the code
  // and the computer's safety ID there.
  const steps = page.locator("[data-steps]");
  await expect(steps).toContainText("Connect a phone");
  await expect(steps).not.toContainText("Connect a device");
  await submit(page, "4821 violet lantern moss");
  await answer(page, MAC);
  await expect(page.getByText("Its Connect a phone window should show")).toBeVisible();
  expect(crashes).toEqual([]);
});

test("a refused code shows its reason, keeps the code and saves nothing", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await open(page);
  await submit(page, "0000 wrong code here");
  await answer(page, "That code did not work");
  await expect(page.getByRole("alert")).toHaveText("That code did not work");
  // The person can fix a typo: the field keeps what was typed, Connect is live.
  await expect(page.getByLabel("Code")).toHaveValue("0000 wrong code here");
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeEnabled();
  expect(await kept(page)).toEqual([]);

  // Trying again clears the old error, then pairs.
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("");
  await answer(page, MAC);
  await expect(page.getByLabel("Safety ID")).toBeVisible();
  expect((await pairs(page)).length).toBe(2);
  expect(crashes).toEqual([]);
});

test("desktop Connect screen: idle, connecting and error stay inside the page", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const crashes = await open(page);
  const fits = () =>
    page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);
  const go = page.getByRole("button", { name: "Connect", exact: true });

  // Idle: empty code, Connect off, no error showing.
  await expect(page.getByLabel("Code")).toHaveValue("");
  await expect(go).toBeDisabled();
  await expect(page.getByRole("alert")).toHaveText("");
  expect(await fits()).toBe(true);

  // Connecting: locked while waiting, nothing saved.
  await submit(page, "4821 violet lantern moss");
  await expect(
    page.getByRole("button", { name: "Connecting…" }),
  ).toBeDisabled();
  expect(await fits()).toBe(true);
  expect(await kept(page)).toEqual([]);

  // Error: a long reason wraps instead of overflowing; the code is kept.
  const reason = "That code did not work. ".repeat(12).trim();
  await answer(page, reason);
  await expect(page.getByRole("alert")).toHaveText(reason);
  await expect(page.getByLabel("Code")).toHaveValue("4821 violet lantern moss");
  await expect(go).toBeEnabled();
  expect(await fits()).toBe(true);
  expect(await kept(page)).toEqual([]);
  expect(crashes).toEqual([]);
});

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`Stop connecting frees the form and drops a late answer, at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const crashes = await open(page);
    await submit(page, "4821 violet lantern moss");
    await expect(
      page.getByRole("button", { name: "Connecting…" }),
    ).toBeDisabled();
    await page.getByRole("button", { name: "Stop connecting" }).click();

    // Back to idle with the typed code kept, nothing saved, no error shown.
    await expect(page.getByLabel("Code")).toHaveValue("4821 violet lantern moss");
    await expect(
      page.getByRole("button", { name: "Connect", exact: true }),
    ).toBeEnabled();
    await expect(
      page.getByRole("button", { name: "Stop connecting" }),
    ).toHaveCount(0);

    // The computer answers after the person stopped: the screen stays put.
    await answer(page, MAC);
    await page.waitForTimeout(100);
    await expect(
      page.getByRole("heading", { name: "Connect your computer" }),
    ).toBeVisible();
    await expect(page.getByLabel("Safety ID")).toHaveCount(0);
    expect(await kept(page)).toEqual([]);

    // A late refusal is dropped the same way, and a fresh try still works.
    await submit(page, "4821 violet lantern moss");
    await page.getByRole("button", { name: "Stop connecting" }).click();
    await answer(page, "That code did not work");
    await page.waitForTimeout(100);
    await expect(page.getByRole("alert")).toHaveText("");
    await submit(page, "4821 violet lantern moss");
    await answer(page, MAC);
    await expect(page.getByLabel("Safety ID")).toBeVisible();
    expect((await pairs(page)).length).toBe(3);
    expect(crashes).toEqual([]);
  });
}

test("a blank code cannot be sent; a typed one reaches the engine as typed", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await open(page);
  const go = page.getByRole("button", { name: "Connect", exact: true });
  await page.getByLabel("Code").fill("   ");
  await expect(go).toBeDisabled();

  // Reading capitals, spaces and commas is the engine's job (its own Rust
  // tests cover that); the screen must not alter or reject what was typed.
  await submit(page, " 4821  Violet, LANTERN moss ");
  expect((await pairs(page)).map((p) => p.code)).toEqual([
    " 4821  Violet, LANTERN moss ",
  ]);
  await answer(page, "“lantren” is not one of Bloop’s words. Check the spelling.");
  await expect(page.getByRole("alert")).toHaveText(
    "“lantren” is not one of Bloop’s words. Check the spelling.",
  );
  expect(await kept(page)).toEqual([]);
  expect(crashes).toEqual([]);
});

test("a code in the web address is ignored: codes are only typed", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes: string[] = [];
  page.on("pageerror", (e) => crashes.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") crashes.push(m.text());
  });
  await page.goto(`${PAGE}#pair=4821+violet%20lantern+moss`);
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  await expect(page.getByLabel("Code")).toHaveValue("");
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeDisabled();
  expect(await pairs(page)).toEqual([]);
  expect(crashes).toEqual([]);
});

test("'They differ' discards the computer and returns to a clean code entry", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await open(page);
  await submit(page, "4821 violet lantern moss");
  await answer(page, MAC);
  await page.getByRole("button", { name: "They differ" }).click();

  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  await expect(page.getByLabel("Code")).toHaveValue("");
  await expect(
    page.getByRole("button", { name: "Connect", exact: true }),
  ).toBeDisabled();
  expect(await kept(page)).toEqual([]);
  expect(crashes).toEqual([]);
});
