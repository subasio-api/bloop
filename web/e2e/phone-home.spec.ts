// The phone stops waiting on the owner's relay when it drops while the page
// runs, the desktop's rule: only after a while, only when no transfer would be
// interrupted, and it keeps the running engine if the move cannot start. The
// rule and the mover run here against stubs and a fake clock; the screens run
// in mock-app.html on a stand-in engine with the waits shortened. No socket
// opens: this does not show a real relay dropping or a real engine moving.
import { expect, test, type Page } from "@playwright/test";
import {
  blocksPhoneMove,
  HOME_CHECK,
  HomeMover,
  HomeWatch,
  homeOf,
  OWN_DROP_WAIT,
  OWN_RETRY_FIRST,
  OWN_RETRY_MAX,
  OwnRetry,
  relayNotice,
} from "../home.ts";

test("only a phone off its own relay says so", () => {
  const text = relayNotice("fallback");
  expect(text).toContain("public relay");
  // It goes back by itself; nobody is asked to reopen anything.
  expect(text).toContain("goes back to it when nothing is moving");
  expect(text).not.toMatch(/reopen|restart|next time/i);
  // Calm and honest: no promise of speed, no blame, nothing to press.
  expect(text).not.toMatch(/error|fail|fast|!/i);
  for (const home of ["own", "public", "none", "", undefined])
    expect(relayNotice(home), String(home)).toBe("");
});

test("a dropped own relay moves the phone only after a while and when idle", () => {
  const w = new HomeWatch();
  expect(w.observe("own", true, false, 0)).toBe(false);
  expect(w.lostSince).toBeUndefined();
  expect(w.observe("own", false, false, 1000)).toBe(false);
  expect(w.lostSince).toBe(1000);
  expect(w.observe("own", false, false, 1000 + OWN_DROP_WAIT - 1)).toBe(false);
  // A brief blip that recovers starts the wait again.
  expect(w.observe("own", true, false, 20_000)).toBe(false);
  expect(w.lostSince).toBeUndefined();
  expect(w.observe("own", false, false, 30_000)).toBe(false);
  // Long enough but busy: not yet, and the drop time stays.
  expect(w.observe("own", false, true, 30_000 + OWN_DROP_WAIT)).toBe(false);
  expect(w.lostSince).toBe(30_000);
  expect(w.observe("own", false, false, 30_001 + OWN_DROP_WAIT)).toBe(true);
  // Any other home never moves.
  for (const home of ["none", "public", "fallback", ""]) {
    const v = new HomeWatch();
    expect(v.observe(home, false, false, 0)).toBe(false);
    expect(v.observe(home, false, false, OWN_DROP_WAIT * 10)).toBe(false);
  }
  // The desktop's numbers.
  expect(OWN_DROP_WAIT).toBe(45_000);
  expect(HOME_CHECK).toBe(5_000);
  // Phone transfers do not survive a new engine: only ended ones allow a move.
  for (const s of ["Complete", "Failed", "Canceled", "Declined", "Withdrawn"])
    expect(blocksPhoneMove(s), s).toBe(false);
  for (const s of ["Request", "Receiving", "Sending", "Asking", "Waiting", "Preparing", "Connecting", "Odd"])
    expect(blocksPhoneMove(s), s).toBe(true);
});

test("an engine without the calls, or with odd answers, never moves", () => {
  expect(homeOf(undefined)).toBeUndefined();
  expect(homeOf({ home: () => "own" })).toBeUndefined();
  expect(homeOf({ home: () => 4, connected: () => false })).toBeUndefined();
  expect(homeOf({ home: () => "own", connected: () => "no" })).toEqual({
    home: "own",
    connected: false,
  });
});

type Fake = { home(): string; connected(): boolean; close(): Promise<void>; n: number; shut: boolean };
function rig(over: Partial<{ fail: boolean; busyAfter: boolean }> = {}) {
  let made = 0;
  const make = (home: string, connected: boolean): Fake => {
    const e: Fake = {
      n: made++,
      shut: false,
      home: () => home,
      connected: () => connected,
      close: async () => void (e.shut = true),
    };
    return e;
  };
  const s = { engine: make("own", false), busy: false, opens: 0, swaps: 0 };
  const mover = new HomeMover<Fake>({
    engine: () => s.engine,
    busy: () => s.busy,
    open: async () => {
      s.opens++;
      if (over.fail) throw new Error("offline");
      if (over.busyAfter) s.busy = true;
      return make("fallback", true);
    },
    swap: (next) => {
      s.swaps++;
      s.engine = next;
    },
  });
  return { s, mover };
}

test("the mover swaps in a public-relay engine and closes the old one", async () => {
  const { s, mover } = rig();
  const first = s.engine;
  expect(await mover.check(0)).toBe("stay");
  expect(await mover.check(OWN_DROP_WAIT - 1)).toBe("stay");
  s.busy = true;
  expect(await mover.check(OWN_DROP_WAIT)).toBe("stay");
  expect(s.opens).toBe(0);
  s.busy = false;
  expect(await mover.check(OWN_DROP_WAIT + 1)).toBe("moved");
  expect(s.opens).toBe(1);
  expect(s.swaps).toBe(1);
  expect(s.engine).not.toBe(first);
  expect(s.engine.home()).toBe("fallback");
  await expect.poll(() => first.shut).toBe(true);
  // On the public relays now: it never moves again.
  expect(await mover.check(OWN_DROP_WAIT * 10)).toBe("stay");
  expect(s.opens).toBe(1);
});

test("a move that cannot start keeps the running engine and waits again", async () => {
  const { s, mover } = rig({ fail: true });
  const first = s.engine;
  await mover.check(0);
  expect(await mover.check(OWN_DROP_WAIT)).toBe("failed");
  expect(s.engine).toBe(first);
  expect(first.shut).toBe(false);
  // Not retried at every look: a full wait first.
  expect(await mover.check(OWN_DROP_WAIT + HOME_CHECK)).toBe("stay");
  expect(s.opens).toBe(1);
  expect(await mover.check(OWN_DROP_WAIT * 2 + HOME_CHECK)).toBe("failed");
  expect(s.opens).toBe(2);
});

test("a transfer that begins while the new engine starts keeps the old one", async () => {
  const { s, mover } = rig({ busyAfter: true });
  const first = s.engine;
  await mover.check(0);
  expect(await mover.check(OWN_DROP_WAIT)).toBe("kept");
  expect(s.engine).toBe(first);
  expect(s.swaps).toBe(0);
  expect(first.shut).toBe(false);
});

test("a fallback phone tries its own relay again with growing waits", () => {
  const r = new OwnRetry();
  // Only a fallback phone ever tries.
  for (const home of ["own", "public", "none", ""]) {
    expect(r.due(home, false, 0), home).toBe(false);
    expect(r.due(home, false, OWN_RETRY_MAX * 10), home).toBe(false);
    expect(r.nextTry).toBeUndefined();
  }
  expect(r.due("fallback", false, 1000)).toBe(false);
  expect(r.nextTry).toBe(1000 + OWN_RETRY_FIRST);
  expect(r.due("fallback", false, 1000 + OWN_RETRY_FIRST - 1)).toBe(false);
  // Due but busy: not now, and the plan stays.
  expect(r.due("fallback", true, 1000 + OWN_RETRY_FIRST)).toBe(false);
  expect(r.nextTry).toBe(1000 + OWN_RETRY_FIRST);
  const t = 1000 + OWN_RETRY_FIRST;
  expect(r.due("fallback", false, t)).toBe(true);
  r.missed(t);
  expect(r.nextTry).toBe(t + OWN_RETRY_FIRST * 2);
  r.missed(t);
  expect(r.nextTry).toBe(t + OWN_RETRY_FIRST * 4);
  for (let i = 0; i < 20; i++) r.missed(t);
  expect(r.nextTry).toBe(t + OWN_RETRY_MAX);
  r.soon(t);
  expect(r.nextTry).toBe(t + OWN_RETRY_FIRST);
  // Back on the own relay: everything is forgotten.
  expect(r.due("own", false, t)).toBe(false);
  expect(r.nextTry).toBeUndefined();
  // The desktop's numbers, and never sooner than moving away.
  expect(OWN_RETRY_FIRST).toBe(60_000);
  expect(OWN_RETRY_MAX).toBe(30 * 60_000);
  expect(OWN_RETRY_FIRST).toBeGreaterThan(OWN_DROP_WAIT);
});

function backRig(over: Partial<{ fail: boolean; settles: boolean; busyAfter: boolean }> = {}) {
  const make = (home: string): Fake => {
    const e: Fake = {
      n: 0,
      shut: false,
      home: () => home,
      connected: () => true,
      close: async () => void (e.shut = true),
    };
    return e;
  };
  const s = { engine: make("fallback"), busy: false, tries: 0, swaps: 0, made: [] as Fake[] };
  const mover = new HomeMover<Fake>({
    engine: () => s.engine,
    busy: () => s.busy,
    open: async () => {
      throw new Error("a fallback phone never moves away again");
    },
    reopen: async () => {
      s.tries++;
      if (over.fail) throw new Error("offline");
      if (over.busyAfter) s.busy = true;
      const e = make(over.settles === false ? "fallback" : "own");
      s.made.push(e);
      return e;
    },
    swap: (next) => {
      s.swaps++;
      s.engine = next;
    },
  });
  return { s, mover };
}

test("a fallback phone goes back to its own relay once it answers, only when idle", async () => {
  const { s, mover } = backRig();
  const first = s.engine;
  expect(await mover.check(0)).toBe("stay");
  expect(await mover.check(OWN_RETRY_FIRST - 1)).toBe("stay");
  s.busy = true;
  expect(await mover.check(OWN_RETRY_FIRST)).toBe("stay");
  expect(s.tries).toBe(0);
  s.busy = false;
  expect(await mover.check(OWN_RETRY_FIRST + 1)).toBe("back");
  expect(s.swaps).toBe(1);
  expect(s.engine.home()).toBe("own");
  await expect.poll(() => first.shut).toBe(true);
  // On the own relay now: no more tries.
  expect(await mover.check(OWN_RETRY_FIRST * 10)).toBe("stay");
  expect(s.tries).toBe(1);
});

test("an own relay that still does not answer keeps the running engine and waits longer", async () => {
  const { s, mover } = backRig({ settles: false });
  const first = s.engine;
  await mover.check(0);
  expect(await mover.check(OWN_RETRY_FIRST)).toBe("missed");
  expect(s.engine).toBe(first);
  expect(first.shut).toBe(false);
  await expect.poll(() => s.made[0].shut).toBe(true);
  // The next try waits twice as long.
  expect(await mover.check(OWN_RETRY_FIRST * 2)).toBe("stay");
  expect(await mover.check(OWN_RETRY_FIRST * 3)).toBe("missed");
  expect(s.tries).toBe(2);
  expect(s.swaps).toBe(0);
});

test("a try that cannot start, or a transfer that begins meanwhile, keeps the running engine", async () => {
  const failing = backRig({ fail: true });
  await failing.mover.check(0);
  expect(await failing.mover.check(OWN_RETRY_FIRST)).toBe("failed");
  expect(failing.s.swaps).toBe(0);
  expect(await failing.mover.check(OWN_RETRY_FIRST * 2)).toBe("stay");

  const busy = backRig({ busyAfter: true });
  const first = busy.s.engine;
  await busy.mover.check(0);
  expect(await busy.mover.check(OWN_RETRY_FIRST)).toBe("kept");
  expect(busy.s.engine).toBe(first);
  expect(first.shut).toBe(false);
  await expect.poll(() => busy.s.made[0].shut).toBe(true);
});

test("a mover without a way back never tries", async () => {
  const { s, mover } = rig();
  s.engine = { ...s.engine, home: () => "fallback", connected: () => true };
  expect(await mover.check(0)).toBe("stay");
  expect(await mover.check(OWN_RETRY_MAX * 2)).toBe("stay");
  expect(s.opens).toBe(0);
});

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
type Mock = {
  push(change: object): void;
  home: string;
  connected: boolean;
  opens: boolean[];
  closed: number;
  failOpen: boolean;
  agains: number;
  ownBack: boolean;
  retryAfter(ms: number): void;
};
const seen = (page: Page) =>
  page.evaluate(() => {
    const m = (window as unknown as { __mock: Mock }).__mock;
    return { opens: [...m.opens], closed: m.closed };
  });
const opens = async (page: Page) => (await seen(page)).opens;
const closed = async (page: Page) => (await seen(page)).closed;
const set = (page: Page, patch: Partial<Mock>) =>
  page.evaluate(
    (p) => void Object.assign((window as unknown as { __mock: Mock }).__mock, p),
    patch,
  );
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
  }, MAC);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () => typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  return errors;
}

for (const [name, width, height] of [
  ["narrow", 320, 640],
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`the phone moves off a dropped own relay once a request is answered at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    // The default stand-in waits on the public relays: it never moves.
    await page.waitForTimeout(500);
    expect(await opens(page)).toEqual([false]);

    await push(page, {
      id: "in-1",
      state: "Request",
      from: MAC.id,
      files: [{ name: "slides.pdf", size: 9 }],
      total: 9,
    });
    await set(page, { home: "own", connected: false });
    await expect(page.locator("section.panel", { hasText: "slides.pdf" })).toBeVisible();
    // The person has not answered: well past the wait, still no move.
    await page.waitForTimeout(900);
    expect(await opens(page)).toEqual([false]);
    expect(await closed(page)).toBe(0);

    // Still on the own relay, as far as the screen knows: nothing said yet.
    await expect(page.locator("[data-relay]")).toHaveCount(0);

    await push(page, { id: "in-1", state: "Declined" });
    await expect.poll(() => opens(page)).toEqual([false, true]);
    await expect.poll(() => closed(page)).toBe(1);
    // The screen says the phone now uses the public relay, calmly.
    const notice = page.locator("[data-relay]");
    await expect(notice).toHaveText(/slower public relay/);
    await expect(notice).toHaveAttribute("role", "status");
    await expect(notice).toBeInViewport();
    // Once moved it stays on the public relays.
    await page.waitForTimeout(500);
    expect(await opens(page)).toEqual([false, true]);
    // The saved computer is still there.
    await expect(page.getByText("MacBook").first()).toBeAttached();
    expect(await page.evaluate(() => JSON.parse(localStorage.getItem("bloop.devices")!).length)).toBe(1);
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("a phone that started without its own relay says so, but not while offline", async ({
  page,
  context,
}) => {
  const errors = await open(page);
  await expect(page.locator("[data-relay]")).toHaveCount(0);
  // As the engine reports when the own relay did not answer at start.
  await set(page, { home: "fallback", connected: true });
  // Any change redraws the screen, as the engine's reports do.
  await push(page, {
    id: "in-2",
    state: "Request",
    from: MAC.id,
    files: [{ name: "notes.txt", size: 3 }],
    total: 3,
  });
  await expect(page.locator("[data-relay]")).toHaveText(/slower public relay/);
  // A fallback engine never moves again.
  await page.waitForTimeout(500);
  expect(await opens(page)).toEqual([false]);

  await context.setOffline(true);
  await expect(page.locator("[data-offline]")).toBeVisible();
  await expect(page.locator("[data-relay]")).toHaveCount(0);
  await context.setOffline(false);
  await expect(page.locator("[data-relay]")).toBeVisible();
  await expect(page.getByText("MacBook").first()).toBeAttached();
  expect(errors).toEqual([]);
});

test("a phone on the public relay goes back to its own relay once it answers and nothing is moving", async ({
  page,
}) => {
  const errors = await open(page);
  const agains = () =>
    page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.agains);
  // Try again after 200 ms here, not a minute; the first try fails.
  await page.evaluate(() =>
    (window as unknown as { __mock: Mock }).__mock.retryAfter(200),
  );
  await set(page, { home: "fallback", connected: true, ownBack: false });
  await push(page, {
    id: "in-3",
    state: "Request",
    from: MAC.id,
    files: [{ name: "draft.txt", size: 3 }],
    total: 3,
  });
  await expect(page.locator("[data-relay]")).toHaveText(/slower public relay/);
  // A request waits for the person: no try while it is open.
  await page.waitForTimeout(700);
  expect(await agains()).toBe(0);
  await push(page, { id: "in-3", state: "Declined" });
  // The own relay still does not answer: the running engine stays.
  await expect.poll(agains).toBeGreaterThanOrEqual(1);
  await expect.poll(() => closed(page)).toBeGreaterThanOrEqual(1);
  await expect(page.locator("[data-relay]")).toHaveText(/slower public relay/);
  const missed = await closed(page);
  // It answers again: the phone goes back, and says nothing more.
  await set(page, { ownBack: true });
  await expect(page.locator("[data-relay]")).toHaveCount(0);
  // The engine it left is closed; once back, no more tries.
  await expect.poll(() => closed(page)).toBeGreaterThan(missed);
  const settled = await agains();
  await page.waitForTimeout(600);
  expect(await agains()).toBe(settled);
  // Never a move away while doing so, and the saved computer stays.
  expect(await opens(page)).toEqual([false]);
  await expect(page.getByText("MacBook").first()).toBeAttached();
  expect(await page.evaluate(() => JSON.parse(localStorage.getItem("bloop.devices")!).length)).toBe(1);
  expect(errors).toEqual([]);
});

test("a move that cannot start keeps the phone working on the old engine", async ({ page }) => {
  const errors = await open(page);
  await set(page, { failOpen: true, home: "own", connected: false });
  await expect.poll(async () => (await opens(page)).length).toBeGreaterThan(1);
  expect(await closed(page)).toBe(0);
  await expect(page.getByText("MacBook").first()).toBeAttached();
  expect(errors).toEqual([]);
});
