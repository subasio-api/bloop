// Offline checks of the paired phone screens. A computer is seeded into the
// page's own storage, WebSocket is replaced by one that never connects, and
// every request to another origin is cut off, so the engine never reaches a
// relay and nothing leaves the test machine. This proves the
// screens and the screen-on cue, not a transfer: the real-engine pairing and
// 100 MB runs stay open (see the stage report).
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

async function paired(page: Page) {
  await page.addInitScript((mac) => {
    // Seed once, so a reload keeps whatever the page did since.
    if (localStorage.getItem("bloop.devices") === null)
      localStorage.setItem("bloop.devices", JSON.stringify([mac]));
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
    const w = window as unknown as { __locks: { open: number; asked: number } };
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
  // Once a send starts, the engine (in the page, not a worker) also fetches
  // over HTTP, which the WebSocket stand-in does not cover. Every request to
  // another origin is cut off here as if the phone had no internet, so no
  // name lookup or connection ever leaves the test machine and the run cannot
  // depend on whether it has a network. The app's own files load as usual.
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
    // The browser logs each request cut off above. Only that failure, for an
    // origin this test blocked, is expected; every other console error fails.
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

const locks = (page: Page) =>
  page.evaluate(
    () =>
      (window as unknown as { __locks: { open: number; asked: number } })
        .__locks,
  );
const pick = (page: Page, ...names: string[]) =>
  page.locator('input[type="file"]').setInputFiles(
    names.map((name) => ({
      name,
      mimeType: "image/jpeg",
      buffer: Buffer.from("not really a photo"),
    })),
  );

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`paired idle screen at ${name} width`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    const crashes = await paired(page);
    await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Choose photos or files" }),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "Send text" })).toBeVisible();
    await expect(page.getByText("MacBook")).toBeVisible();
    // Idle: no screen-on cue, no wake lock.
    await expect(page.locator(".hint")).toHaveCount(0);
    expect((await locks(page)).asked).toBe(0);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(crashes).toEqual([]);
  });
}

test("picked files can be trimmed and offer a send to the one computer", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await paired(page);
  await pick(page, "a.jpg", "b.jpg");
  await expect(page.getByText("a.jpg")).toBeVisible();
  await expect(page.getByText("b.jpg")).toBeVisible();
  await page.getByRole("button", { name: "Leave out a.jpg" }).click();
  await expect(page.getByText("a.jpg")).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Send to MacBook" }).first(),
  ).toBeVisible();
  await expect(page.getByLabel("Message (optional)")).toBeVisible();
  expect(crashes).toEqual([]);
});

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`with two computers, picked files go to the one tapped at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const PC = {
      id: "cd".repeat(32),
      name: "Office PC with a very long name that must not push the page wider",
      route: "r-pc",
    };
    // Runs before the helper's own seed, which only fills an empty store.
    await page.addInitScript(
      ([a, b]) => {
        if (localStorage.getItem("bloop.devices") === null)
          localStorage.setItem("bloop.devices", JSON.stringify([a, b]));
      },
      [MAC, PC],
    );
    const crashes = await paired(page);
    await expect(page.getByLabel("Devices", { exact: true })).toContainText(
      "MacBook",
    );
    await expect(page.getByLabel("Devices", { exact: true })).toContainText(
      "Office PC",
    );
    await pick(page, "a.jpg");
    // No guessing between two: the choice is the tap on a computer.
    await expect(page.getByText("Tap a device below to send.")).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Send to MacBook" }),
    ).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Send to" })).toBeVisible();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    await page.getByTitle(`Send to ${PC.name}`).click();
    await expect(
      page.getByRole("button", { name: /^Cancel a\.jpg/ }),
    ).toBeVisible();
    await expect(page.locator(".hint[role=status]")).toContainText(
      "Keep Bloop open",
    );
    // Nothing is left staged for the other computer.
    await expect(page.getByText("Tap a device below to send.")).toHaveCount(0);
    expect(crashes).toEqual([]);
  });
}

test("empty files are left out with a calm notice, and a dismissed picker changes nothing", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await paired(page);
  const file = (name: string, body: string) => ({
    name,
    mimeType: "image/jpeg",
    buffer: Buffer.from(body),
  });
  const input = page.locator('input[type="file"]');
  // Only empty files: nothing is staged and the person is told why.
  await input.setInputFiles([file("empty.jpg", "")]);
  await expect(page.locator("[data-notice]")).toHaveText(
    "empty.jpg is empty, so it was left out.",
  );
  await expect(
    page.getByRole("button", { name: "Choose photos or files" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /^Send to/ })).toHaveCount(0);
  // A dismissed picker leaves the notice and the screen as they were.
  await input.setInputFiles([]);
  await expect(page.locator("[data-notice]")).toHaveCount(1);
  // A mix: the real file is staged, the empty ones are counted.
  await input.setInputFiles([
    file("a.jpg", "photo"),
    file("e1.jpg", ""),
    file("e2.jpg", ""),
  ]);
  await expect(page.getByText("a.jpg")).toBeVisible();
  await expect(page.getByText("e1.jpg")).toHaveCount(0);
  await expect(page.locator("[data-notice]")).toHaveText(
    "2 empty files were left out.",
  );
  // Sending clears the notice.
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  await expect(page.locator("[data-notice]")).toHaveCount(0);
  expect(crashes).toEqual([]);
});

test("typed text becomes a staged note", async ({ page }) => {
  const crashes = await paired(page);
  await page.getByRole("button", { name: "Send text" }).click();
  const add = page.getByRole("button", { name: "Add text" });
  await expect(add).toBeDisabled();
  await page.getByLabel("Text to send").fill("hello");
  await add.click();
  await expect(page.getByText("Note.txt")).toBeVisible();
  expect(crashes).toEqual([]);
});

test("a send in flight shows the screen-on cue and holds a wake lock", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await paired(page);
  await pick(page, "a.jpg");
  await page.getByLabel("Message (optional)").fill("for you");
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  const cue = page.locator(".hint[role=status]");
  await expect(cue).toContainText("Keep Bloop open");
  await expect(cue).toHaveAttribute("data-screen", "on");
  expect((await locks(page)).asked).toBeGreaterThan(0);
  await expect(
    page.getByRole("button", { name: /^Cancel a\.jpg/ }),
  ).toBeVisible();
  expect(crashes).toEqual([]);
});

test("canceling a send releases the wake lock and drops the screen-on cue", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const crashes = await paired(page);
  await pick(page, "a.jpg");
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  const cue = page.locator(".hint[role=status]");
  await expect(cue).toHaveAttribute("data-screen", "on");
  await expect.poll(async () => (await locks(page)).open).toBe(1);
  // The engine ends a send that is still looking for the computer.
  await page.getByRole("button", { name: /^Cancel a\.jpg/ }).click();
  await expect(
    page.getByRole("button", { name: /^Remove a\.jpg/ }),
  ).toBeVisible();
  await expect(cue).toHaveCount(0);
  await expect.poll(async () => (await locks(page)).open).toBe(0);
  expect(crashes).toEqual([]);
});

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`a computer can be renamed at ${name} width and keeps its name after a reload`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const crashes = await paired(page);
    // The browser's own prompt must never be used.
    page.on("dialog", (d) => {
      crashes.push(`unexpected ${d.type()} dialog`);
      void d.dismiss();
    });
    const field = page.getByLabel("Name for this computer");
    const inView = async () =>
      expect(
        await field.evaluate((el) => {
          const r = el.getBoundingClientRect();
          return r.left >= 0 && r.right <= innerWidth;
        }),
      ).toBe(true);
    await page.getByRole("button", { name: "More about MacBook" }).click();
    await page.getByRole("button", { name: "Rename MacBook" }).click();
    await expect(field).toBeFocused();
    await expect(field).toHaveValue("MacBook");
    await inView();
    await field.fill("  Desk   Mac  ");
    await page.getByRole("button", { name: "Save name" }).click();
    await expect(field).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "Desk Mac",
    );
    await expect(page.getByRole("heading", { level: 1 })).not.toContainText(
      "MacBook",
    );
    // An empty name changes nothing.
    await page.getByRole("button", { name: "Rename Desk Mac" }).click();
    await field.fill("   ");
    await field.press("Enter");
    await expect(field).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "Desk Mac",
    );
    // Cancelling, or pressing Escape, changes nothing.
    await page.getByRole("button", { name: "Rename Desk Mac" }).click();
    await field.fill("Other");
    await page.getByRole("button", { name: "Cancel rename" }).click();
    await expect(field).toHaveCount(0);
    await page.getByRole("button", { name: "Rename Desk Mac" }).click();
    await field.fill("Other");
    await field.press("Escape");
    await expect(field).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "Desk Mac",
    );
    await expect(page.getByRole("heading", { level: 1 })).not.toContainText(
      "Other",
    );
    const saved = await page.evaluate(() =>
      JSON.parse(localStorage.getItem("bloop.devices")!),
    );
    expect(saved).toEqual([{ ...MAC, name: "Desk Mac" }]);
    await page.reload();
    await expect(page.getByLabel("Devices", { exact: true })).toContainText(
      "Desk Mac",
    );
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(crashes).toEqual([]);
  });
}

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`disconnecting asks in the page at ${name} width, and only a confirm disconnects`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const crashes = await paired(page);
    // The browser's own confirm must never be used.
    page.on("dialog", (d) => {
      crashes.push(`unexpected ${d.type()} dialog`);
      void d.dismiss();
    });
    const ask = () =>
      page
        .getByRole("button", { name: "Disconnect MacBook", exact: true })
        .click();
    const confirm = page.getByRole("button", {
      name: "Confirm disconnect MacBook",
    });
    const stored = () =>
      page.evaluate(() => JSON.parse(localStorage.getItem("bloop.devices")!));

    await page.getByRole("button", { name: "More about MacBook" }).click();
    // Keep, and Escape, leave the computer paired.
    await ask();
    await expect(confirm).toBeVisible();
    await expect(confirm).toBeFocused();
    expect(
      await confirm.evaluate((el) => {
        const r = el.getBoundingClientRect();
        return r.left >= 0 && r.right <= innerWidth;
      }),
    ).toBe(true);
    await page.getByRole("button", { name: "Keep MacBook" }).click();
    await expect(confirm).toHaveCount(0);
    await expect(page.getByRole("heading", { level: 1 })).toContainText(
      "MacBook",
    );
    await ask();
    await confirm.press("Escape");
    await expect(confirm).toHaveCount(0);
    expect(await stored()).toEqual([MAC]);
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);

    // Confirming forgets it and returns to pairing.
    await ask();
    await confirm.click();
    await expect(
      page.getByRole("heading", { name: "Connect a device" }),
    ).toBeVisible();
    expect(await stored()).toEqual([]);
    expect(crashes).toEqual([]);
  });
}
