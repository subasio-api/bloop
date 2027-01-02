// How often the desktop window asks its core what is going on. The window runs
// for real in the browser with a stand-in for the core that counts questions;
// nothing here starts Bloop.
import { expect, test, type Page } from "@playwright/test";
import { pace } from "../../ui/format";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";

const job = (state: string) => ({
  id: "in-1",
  file: "film.mov",
  count: 1,
  total: 100,
  done: 10,
  speed: 1,
  route: "LAN",
  rtt: 1,
  state,
  error: "",
  peer: "ab".repeat(32),
  sending: false,
  stalled: false,
  failed: 0,
  notes: [],
  retry: false,
  programs: 0,
  message: "",
  at: 1,
});

type Core = { asked: string[]; slow: number; hidden: boolean };
const core = (page: Page, run: (c: Core) => unknown) =>
  page.evaluate(`(${run.toString()})(window.__core)`) as Promise<unknown>;

async function launch(page: Page, jobs: object[] = []) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript((jobs) => {
    const w = window as unknown as Record<string, unknown>;
    const c = { asked: [] as string[], slow: 0, hidden: false };
    w.__core = c;
    Object.defineProperty(document, "hidden", { get: () => c.hidden });
    const callbacks: ((e: unknown) => void)[] = [];
    const snapshot = {
      seq: 1,
      sharing: false,
      version: "0.0.0",
      name: "Test Mac",
      key: "k",
      id: "AAAA BBBB",
      online: true,
      relayStatus: "Connected",
      discovery: true,
      presence: {},
      warnings: [],
      folder: "/tmp",
      peers: [],
      args: [],
      jobs,
      history: [],
      held: [],
      pairing: null,
      preparing: null,
      prefs: {
        light: true,
        offline: false,
        trusted: [],
        login: false,
        saved: {},
      },
    };
    w.isTauri = true;
    w.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main", windowLabel: "main" },
      },
      transformCallback: (run: (e: unknown) => void) => callbacks.push(run),
      invoke: async (
        cmd: string,
        args: { op?: string; event?: string; handler?: number },
      ) => {
        if (cmd === "plugin:event|listen" && args.event === "jobs")
          w.__tick = (payload: unknown) =>
            callbacks[args.handler! - 1]({ event: "jobs", id: 1, payload });
        if (cmd !== "command") return 1;
        c.asked.push(args.op ?? "");
        if (args.op !== "snapshot") return null;
        await new Promise((r) => setTimeout(r, c.slow));
        return structuredClone(snapshot);
      },
    };
  }, jobs);
  await page.goto(DESKTOP);
  await expect
    .poll(() => core(page, (c) => c.asked.includes("snapshot")))
    .toBe(true);
  return errors;
}

/** Snapshots asked for during `ms`. */
async function rate(page: Page, ms: number) {
  await core(page, (c) => (c.asked.length = 0));
  await page.waitForTimeout(ms);
  return (await core(
    page,
    (c) => c.asked.filter((o) => o === "snapshot").length,
  )) as number;
}

test("hiding and showing the window never starts a second poll", async ({
  page,
}) => {
  const errors = await launch(page);
  // Hide and show again while an answer is still on its way, several times.
  await core(page, (c) => (c.slow = 400));
  for (let i = 0; i < 6; i++) {
    await page.evaluate(() => {
      const c = (window as unknown as { __core: Core }).__core;
      for (const hidden of [true, false]) {
        c.hidden = hidden;
        document.dispatchEvent(new Event("visibilitychange"));
      }
    });
    await page.waitForTimeout(50);
  }
  await core(page, (c) => (c.slow = 0));
  await page.waitForTimeout(600);
  // One poll every 1.6 s when nothing moves.
  expect(await rate(page, 5000)).toBeLessThanOrEqual(4);
  expect(errors).toEqual([]);
});

// Transfers push their own progress, so while one moves the window only looks
// again about once a second, for what a push does not carry.
for (const state of ["Transferring", "Holding"])
  test(`a job that is ${state} is looked at more often`, async ({ page }) => {
    await launch(page, [job(state)]);
    expect(await rate(page, 3000)).toBeGreaterThanOrEqual(2);
  });

const tick = (page: Page, seq: number, over: object) =>
  page.evaluate(
    ([seq, job]) =>
      (window as unknown as { __tick: (p: unknown) => void }).__tick({
        seq,
        jobs: [job],
      }),
    [seq, { ...job("Transferring"), ...over }] as const,
  );

test("pushed progress moves the bar, and a new state is asked about at once", async ({
  page,
}) => {
  const errors = await launch(page, [job("Transferring")]);
  const bar = page.locator(".transfers progress");
  await expect(bar).toHaveAttribute("value", "10");
  await core(page, (c) => (c.slow = 100_000));
  await tick(page, 5, { done: 60 });
  await expect(bar).toHaveAttribute("value", "60");
  // One that was read earlier changes nothing.
  await tick(page, 4, { done: 20 });
  await page.waitForTimeout(100);
  await expect(bar).toHaveAttribute("value", "60");
  await core(page, (c) => (c.slow = 0));
  await page.waitForTimeout(1200);
  await core(page, (c) => (c.asked.length = 0));
  await tick(page, 9, { state: "Paused", done: 70 });
  await expect
    .poll(() => core(page, (c) => c.asked.length), { timeout: 400 })
    .toBeGreaterThan(0);
  expect(errors).toEqual([]);
});

test("every desktop dialog and section opens", async ({ page }) => {
  const errors = await launch(page, [job("Transferring")]);
  const dialog = page.getByRole("dialog");
  const shut = () => dialog.getByRole("button", { name: "Close" }).click();
  const press = (name: string | RegExp) =>
    page.getByRole("button", { name }).first().click();
  for (const [button, title] of [
    ["Settings", "Settings"],
    ["Write text", "Send text"],
    ["Connect a device", "Connect a device"],
    ["Connect a phone", "Connect a phone"],
    [/Ready|Nearby only/, "Connection"],
  ] as const) {
    await press(button);
    await expect(dialog).toHaveAccessibleName(title);
    await shut();
  }
  await press("Settings");
  await dialog.getByRole("button", { name: "Manage devices" }).click();
  await expect(dialog).toHaveAccessibleName("Devices");
  await dialog.getByRole("button", { name: "Connect a device" }).click();
  await dialog.getByText("Send once, without connecting").click();
  await dialog.getByRole("button", { name: "Use a ticket" }).click();
  await expect(dialog.getByLabel("Transfer ticket")).toBeVisible();
  await shut();
  await press(/Transfer history/);
  await expect(
    page.getByRole("button", { name: /Transfer history/ }),
  ).toHaveAttribute("aria-expanded", "true");
  expect(errors).toEqual([]);
});

test("a slow line shows its real speed", () => {
  expect(pace(0.046)).toBe("46.0 KB/s");
  expect(pace(12.34)).toBe("12.3 MB/s");
  expect(pace(1180)).toBe("1.2 GB/s");
  expect(pace(0)).toBe("0 B/s");
});
