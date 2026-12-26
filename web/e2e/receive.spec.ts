// Offline check of a receive that finishes: the screens accept, hold the screen
// on while receiving, let go on Complete, and offer Save for the received file.
// mock-app.html runs the app's own Shell on a stand-in engine; the check pushes
// the changes in by hand and the stand-in hands one file to the app's own
// receive store. No socket opens. This shows the screens' reaction, not the
// real engine receiving; that needs real endpoints.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const FILE = { name: "photo.jpg", size: 5 };

type Mock = {
  push(change: object): void;
  asked: string[];
  receive(id: string, name: string, text: string): Promise<void>;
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
    // No share sheet: Save falls back to one download per file.
    Object.defineProperty(navigator, "canShare", { value: undefined });
    const w = window as unknown as { __locks: Locks };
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

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`a receive that completes lets go of the lock and offers Save at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    const cue = page.locator(".hint[role=status]");

    // A request nobody has answered holds no lock and shows no cue.
    await push(page, {
      id: "in-1",
      state: "Request",
      from: MAC.id,
      files: [FILE],
      total: FILE.size,
    });
    const panel = page.locator("section.panel", { hasText: FILE.name });
    await expect(panel.getByRole("heading")).toHaveText(
      "MacBook wants to send photo.jpg",
    );
    await expect(cue).toHaveCount(0);
    expect((await locks(page)).open).toBe(0);

    await panel.getByRole("button", { name: "Accept" }).click();
    await expect
      .poll(() =>
        page.evaluate(
          () => (window as unknown as { __mock: Mock }).__mock.asked,
        ),
      )
      .toEqual(["accept:in-1:all"]);

    await push(page, { id: "in-1", state: "Receiving", done: 2, total: 5 });
    await expect(cue).toHaveAttribute("data-screen", "on");
    await expect.poll(async () => (await locks(page)).open).toBe(1);
    // Nothing to save while it is still arriving.
    await expect(page.getByRole("button", { name: "Save" })).toHaveCount(0);

    await page.evaluate(
      ([id, file]) =>
        (window as unknown as { __mock: Mock }).__mock.receive(
          id,
          file,
          "photo",
        ),
      ["in-1", FILE.name] as const,
    );
    await push(page, { id: "in-1", state: "Complete", done: 5, total: 5 });

    await expect(page.getByText("From MacBook")).toBeVisible();
    await expect(cue).toHaveCount(0);
    await expect.poll(async () => (await locks(page)).open).toBe(0);
    expect((await locks(page)).asked).toBe(1);

    const save = page.getByRole("button", { name: "Save", exact: true });
    await expect(save).toBeVisible();
    const [download] = await Promise.all([
      page.waitForEvent("download"),
      save.click(),
    ]);
    expect(download.suggestedFilename()).toBe(FILE.name);
    await expect(
      page.getByRole("button", { name: "Save again" }),
    ).toBeVisible();

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });

  test(`removing an unsaved received transfer asks first at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await push(page, {
      id: "in-2",
      state: "Request",
      from: MAC.id,
      files: [FILE],
      total: FILE.size,
    });
    await page
      .locator("section.panel", { hasText: FILE.name })
      .getByRole("button", { name: "Accept" })
      .click();
    await push(page, { id: "in-2", state: "Receiving", done: 2, total: 5 });
    await page.evaluate(
      ([id, file]) =>
        (window as unknown as { __mock: Mock }).__mock.receive(
          id,
          file,
          "photo",
        ),
      ["in-2", FILE.name] as const,
    );
    await push(page, { id: "in-2", state: "Complete", done: 5, total: 5 });
    await expect(page.getByText("From MacBook")).toBeVisible();

    const remove = page.getByRole("button", {
      name: `Remove ${FILE.name} from the list`,
    });
    const row = page.locator("section.transfer", { hasText: FILE.name });
    const confirm = page.getByRole("button", {
      name: `Confirm remove ${FILE.name}`,
    });
    const save = page.getByRole("button", { name: "Save", exact: true });
    const dialogs: string[] = [];
    page.on("dialog", (d) => {
      dialogs.push(d.message());
      void d.dismiss();
    });
    const fits = async () =>
      expect(
        await page.evaluate(
          () =>
            document.documentElement.scrollWidth <=
            document.documentElement.clientWidth,
        ),
      ).toBe(true);

    // Keep leaves the row and its Save button.
    await remove.click();
    await expect(page.getByText("without saving?")).toBeVisible();
    await expect(confirm).toBeFocused();
    await expect(confirm).toBeInViewport();
    await fits();
    await page.getByRole("button", { name: "Keep" }).click();
    await expect(row).toHaveCount(1);
    await expect(save).toBeVisible();

    // Escape also keeps it.
    await remove.click();
    await expect(confirm).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(confirm).toHaveCount(0);
    await expect(save).toBeVisible();

    // Confirming removes the row.
    await remove.click();
    await confirm.click();
    await expect(row).toHaveCount(0);
    expect(dialogs).toEqual([]);

    expect(errors).toEqual([]);
  });
}
