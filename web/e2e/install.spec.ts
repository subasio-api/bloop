// Offline checks of the Home Screen install hint and the manual screen-on cue.
// pwa.spec.ts covers the manifest and worker, paired.spec.ts the wake lock
// being taken and released; this covers what those leave out: when the install
// screen shows, how it is skipped, and the cue wording when the browser has no
// wake lock. No socket is opened: WebSocket is replaced by one that never
// connects.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const IPHONE =
  "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1";

type Options = { standalone?: boolean; seed?: boolean; noLock?: boolean };

async function open(page: Page, o: Options = {}) {
  await page.addInitScript(
    ([mac, o]) => {
      if (o.seed && localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
      if (o.standalone)
        Object.defineProperty(navigator, "standalone", { value: true });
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
      if (o.noLock)
        Object.defineProperty(navigator, "wakeLock", { value: undefined });
    },
    [MAC, o] as const,
  );
  // Once a send starts, the engine also fetches over HTTP, which the WebSocket
  // stand-in does not cover. Cut every request to another origin off as if the
  // phone were offline, so the run never depends on the machine's network, and
  // accept only that failure for the origins blocked here.
  const app = new URL(ORIGIN).origin;
  const blocked = new Set<string>();
  await page.route(
    (url) => /^(https?|wss?):$/.test(url.protocol) && url.origin !== app,
    (route) => {
      blocked.add(new URL(route.request().url()).origin);
      return route.abort("internetdisconnected");
    },
  );
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(e.message));
  page.on("console", (m) => {
    if (m.type() !== "error") return;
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
    problems.push(text);
  });
  await page.goto(ORIGIN);
  return problems;
}

const installHeading = (page: Page) =>
  page.getByRole("heading", { name: "Add Bloop to your Home Screen" });

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test.describe(`iPhone in Safari at ${name} width`, () => {
    test.use({ userAgent: IPHONE, hasTouch: true });

    test("shows the install steps and fits the screen", async ({ page }) => {
      await page.setViewportSize({ width, height });
      const problems = await open(page);
      await expect(installHeading(page)).toBeVisible();
      await expect(page.getByText("Add to Home Screen").nth(0)).toBeVisible();
      await expect(
        page.getByRole("button", { name: "Use it in Safari this time" }),
      ).toBeVisible();
      // Nothing is started or asked for before the app is installed.
      await expect(
        page.getByRole("heading", { name: "Connect your computer" }),
      ).toHaveCount(0);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      expect(problems).toEqual([]);
    });
  });
}

test.describe("iPhone in Safari", () => {
  test.use({ userAgent: IPHONE, hasTouch: true });

  test("skipping the hint carries on to connecting", async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 812 });
    const problems = await open(page);
    await page.getByRole("button", { name: "Use it in Safari this time" }).click();
    await expect(installHeading(page)).toHaveCount(0);
    await expect(
      page.getByRole("heading", { name: "Connect your computer" }),
    ).toBeVisible();
    expect(problems).toEqual([]);
  });

  test("a paired phone still sees the hint until the app is installed", async ({
    page,
  }) => {
    const problems = await open(page, { seed: true });
    await expect(installHeading(page)).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Choose photos or files" }),
    ).toHaveCount(0);
    expect(problems).toEqual([]);
  });
});

test.describe("iPhone from the Home Screen", () => {
  test.use({ userAgent: IPHONE, hasTouch: true });

  test("goes straight to the app without the hint", async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 812 });
    const problems = await open(page, { standalone: true });
    await expect(
      page.getByRole("heading", { name: "Connect your computer" }),
    ).toBeVisible();
    await expect(installHeading(page)).toHaveCount(0);
    expect(problems).toEqual([]);
  });
});

test("a desktop browser never shows the install hint", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  const problems = await open(page);
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  await expect(installHeading(page)).toHaveCount(0);
  expect(problems).toEqual([]);
});

test("without a wake lock the cue asks the person to keep the screen on", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const problems = await open(page, { seed: true, noLock: true });
  await page.locator('input[type="file"]').setInputFiles([
    {
      name: "a.jpg",
      mimeType: "image/jpeg",
      buffer: Buffer.from("not really a photo"),
    },
  ]);
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  const cue = page.locator(".hint[role=status]");
  await expect(cue).toHaveAttribute("data-screen", "manual");
  await expect(cue).toContainText("Keep Bloop open and your screen on");
  expect(problems).toEqual([]);
});
