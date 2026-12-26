// Offline check of the receive side's unhappy states: an incoming transfer that
// fails, and a Save that the phone refuses or the person closes. mock-app.html
// runs the app's own Shell on a stand-in engine; changes are pushed in by hand
// and no socket opens. This shows the screens' reaction, not the real engine
// failing or the real iOS share sheet.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const FILE = { name: "photo.jpg", size: 5 };

type Mock = {
  push(change: object): void;
  receive(id: string, name: string, text: string): Promise<void>;
  lose(id: string): void;
};
type Locks = { open: number; asked: number };
const locks = (page: Page) =>
  page.evaluate(() => (window as unknown as { __locks: Locks }).__locks);
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );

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
    // A share sheet whose outcome the check chooses: "fail", "close" or "ok".
    const w = window as unknown as { __share: string; __locks: Locks };
    w.__share = "ok";
    Object.defineProperty(navigator, "canShare", {
      configurable: true,
      value: () => true,
    });
    Object.defineProperty(navigator, "share", {
      configurable: true,
      value: async () => {
        if (w.__share === "fail") throw new Error("share refused");
        if (w.__share === "close")
          throw Object.assign(new Error("closed"), { name: "AbortError" });
      },
    });
    w.__locks = { open: 0, asked: 0 };
    Object.defineProperty(navigator, "wakeLock", {
      value: {
        request: async () => {
          w.__locks.asked++;
          w.__locks.open++;
          const target = new EventTarget();
          return Object.assign(target, {
            released: false,
            type: "screen",
            release: async () => {
              w.__locks.open--;
              target.dispatchEvent(new Event("release"));
            },
          });
        },
      },
    });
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

async function accepted(page: Page, id: string) {
  await push(page, {
    id,
    state: "Request",
    from: MAC.id,
    files: [FILE],
    total: FILE.size,
  });
  await page
    .locator("section.panel", { hasText: FILE.name })
    .getByRole("button", { name: "Accept" })
    .click();
  await push(page, { id, state: "Receiving", done: 2, total: 5 });
  await expect.poll(async () => (await locks(page)).open).toBe(1);
}

async function completed(page: Page, id: string) {
  await accepted(page, id);
  await page.evaluate(
    ([i, file]) =>
      (window as unknown as { __mock: Mock }).__mock.receive(i, file, "photo"),
    [id, FILE.name] as const,
  );
  await push(page, { id, state: "Complete", done: 5, total: 5 });
  await expect(page.getByText("From MacBook")).toBeVisible();
}

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`an incoming transfer that fails shows why and offers no Save at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await accepted(page, "in-f");

    await push(page, { id: "in-f", state: "Failed", error: "Connection lost" });
    const row = page.locator("section.transfer", { hasText: FILE.name });
    await expect(row.getByText("Connection lost")).toBeVisible();
    await expect(page.locator(".hint[role=status]")).toHaveCount(0);
    await expect.poll(async () => (await locks(page)).open).toBe(0);
    await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);
    // A received transfer is not retried from here; it can only be removed,
    // and with nothing saved there is nothing to confirm.
    await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
    await row
      .getByRole("button", { name: `Remove ${FILE.name} from the list` })
      .click();
    await expect(row).toHaveCount(0);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("a Save the phone refuses says so and can be tried again", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await completed(page, "in-s");
  await page.evaluate(() => {
    (window as unknown as { __share: string }).__share = "fail";
  });

  const save = page.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect(
    page.getByText("Your phone could not save these. Try again."),
  ).toBeVisible();
  // Still unsaved: the button stays Save, not "Save again".
  await expect(save).toBeVisible();
  await expect(page.getByRole("button", { name: "Save again" })).toHaveCount(0);

  await page.evaluate(() => {
    (window as unknown as { __share: string }).__share = "ok";
  });
  await save.click();
  await expect(
    page.getByRole("button", { name: "Save again" }),
  ).toBeVisible();
  await expect(
    page.getByText("Your phone could not save these. Try again."),
  ).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a Save whose files the phone no longer holds says so", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await completed(page, "in-g");
  await page.evaluate(() =>
    (window as unknown as { __mock: Mock }).__mock.lose("in-g"),
  );

  const save = page.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect(
    page.getByText("These files are no longer on this phone."),
  ).toBeVisible();
  await expect(save).toBeVisible();
  await expect(page.getByRole("button", { name: "Save again" })).toHaveCount(0);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > innerWidth,
    ),
  ).toBe(false);
  expect(errors).toEqual([]);
});

test("a transfer that is waiting shows why, keeps the screen on and can be canceled", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await accepted(page, "in-w");

  await push(page, {
    id: "in-w",
    state: "Waiting",
    error: "Waiting for the connection to come back",
  });
  const row = page.locator("section.transfer", { hasText: FILE.name });
  await expect(
    row.getByText("Waiting for the connection to come back"),
  ).toBeVisible();
  // Not over: the transfer can still finish, so the screen stays on, it is
  // canceled rather than removed, and there is nothing to save or retry yet.
  expect((await locks(page)).open).toBe(1);
  await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Retry" })).toHaveCount(0);
  await expect(
    row.getByRole("button", { name: `Cancel ${FILE.name}` }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > innerWidth,
    ),
  ).toBe(false);

  // It picks up where it left off.
  await push(page, { id: "in-w", state: "Receiving", done: 3, total: 5 });
  await expect(
    row.getByText("Waiting for the connection to come back"),
  ).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a request the sender withdraws leaves the prompt and shows why", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await push(page, {
    id: "in-x",
    state: "Request",
    from: MAC.id,
    files: [FILE],
    total: FILE.size,
  });
  const prompt = page.locator("section.panel", { hasText: FILE.name });
  await expect(prompt.getByRole("button", { name: "Accept" })).toBeVisible();

  await push(page, { id: "in-x", state: "Canceled", error: "MacBook canceled" });
  // The prompt is gone, so nothing can be accepted for a transfer that ended.
  await expect(page.getByRole("button", { name: "Accept" })).toHaveCount(0);
  const row = page.locator("section.transfer", { hasText: FILE.name });
  await expect(row.getByText("MacBook canceled")).toBeVisible();
  await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);
  expect((await locks(page)).open).toBe(0);
  await row
    .getByRole("button", { name: `Remove ${FILE.name} from the list` })
    .click();
  await expect(row).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("closing the share sheet is not an error and does not count as saved", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await completed(page, "in-c");
  await page.evaluate(() => {
    (window as unknown as { __share: string }).__share = "close";
  });

  const save = page.getByRole("button", { name: "Save", exact: true });
  await save.click();
  await expect(page.getByText("From MacBook")).toBeVisible();
  await expect(page.getByText(/could not save/)).toHaveCount(0);
  await expect(save).toBeVisible();
  await expect(page.getByRole("button", { name: "Save again" })).toHaveCount(0);
  expect(errors).toEqual([]);
});
