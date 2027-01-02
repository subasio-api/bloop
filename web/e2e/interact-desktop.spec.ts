// Bloop Interact in the desktop window: off shows nothing, a call is answered
// here, a private window asks once more, and a shown window is drawn point for
// point, takes files and shows what somebody points at for a moment.
import { expect, test, type Page } from "@playwright/test";
import {
  heldWords,
  overWords,
  weakWords,
  whyEnded,
} from "../../ui/call-words.ts";
import { callable } from "../../ui/call-view.tsx";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const MAYA = "ab".repeat(32);
const PHONE = "cd".repeat(32);
const person = (id: string, name: string, kind: string, interact: boolean) => {
  const perms = { auto_accept: false, away_hold: false, interact };
  return {
    id: name,
    name,
    color: "",
    notes: "",
    root: null,
    root_claim: null,
    tier: "trusted",
    perms,
    effective: perms,
    offered: { ...perms, interact: true },
    muted: false,
    hold_paused: false,
    hold_quota: 0,
    hold_expiry_ms: 0,
    devices: [
      {
        key: id,
        name,
        kind,
        caps: [],
        reach: "online",
        last_seen: 0,
        replaces: null,
      },
    ],
    last_seen: 0,
  };
};
const start = {
  seq: 1,
  sharing: false,
  version: "0.0.0",
  name: "Studio",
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
  jobs: [],
  history: [],
  held: [],
  pairing: null,
  preparing: null,
  modules: ["message", "interact", "reach"],
  people: {
    alerts: [],
    hold_total: 0,
    people: [
      person(MAYA, "Maya", "computer", true),
      person(PHONE, "Phone", "phone", true),
    ],
  },
  prefs: {
    light: true,
    offline: false,
    trusted: [],
    login: false,
    saved: { [MAYA]: "Maya", [PHONE]: "Phone" },
    phones: [PHONE],
    modules: {} as Record<string, boolean>,
  },
};
const talking = {
  peer: MAYA,
  incoming: false,
  state: "talking",
  why: null,
  muted: false,
  they_muted: false,
  mic: true,
  weak: false,
  shares: null,
  picture: "moving",
  watches: false,
};
type Call = { op: string; value: string; paths?: string[] };

async function launch(page: Page, on = true) {
  await page.addInitScript(
    ([snapshot, on]: any) => {
      const w = window as any;
      w.__calls = [];
      w.__snapshot = snapshot;
      if (on) snapshot.call = { now: null };
      w.isTauri = true;
      const heard: Record<number, (x: any) => void> = {};
      let next = 0;
      const events: Record<string, number> = {};
      w.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: (f: any) => ((heard[++next] = f), next),
        unregisterCallback: (id: number) => delete heard[id],
        invoke: async (cmd: string, args: any = {}) => {
          if (cmd === "look") {
            let index = 0;
            const id = args.to.id;
            w.__calls.push({ op: "look", value: "" });
            // As Tauri hands on bytes.
            w.__page = (bytes: number[]) =>
              heard[id]?.({
                index: index++,
                message: new Uint8Array(bytes).buffer,
              });
            return null;
          }
          if (cmd !== "command") {
            if (args.event) {
              events[args.event] = args.handler;
              w.__calls.push({ op: "listen", value: args.event });
            }
            return 1;
          }
          const { op, value, paths } = args;
          if (op === "snapshot") return structuredClone(w.__snapshot);
          w.__calls.push({ op, value, paths });
          const s = w.__snapshot;
          if (op === "module") {
            const { name, on } = JSON.parse(value);
            s.prefs.modules[name] = on;
            s.call = on ? { now: null } : undefined;
          }
          if (op === "call-answer") s.call.now.state = "talking";
          if (op === "call-mute") s.call.now.muted = value === "on";
          if (op === "call-end") s.call.now = null;
          const shown = s.call?.now ?? s.call?.room;
          if (op === "call-share") shown.shares = "Safari";
          if (op === "call-unshare") shown.shares = null;
          if (op === "pick") return ["/a/plan.pdf"];
          if (op === "call-windows") {
            if (w.__blind) throw w.__blind;
            return [
              { id: 1, app: "Editor", title: "main.rs", private: false },
              { id: 2, app: "Safari", title: "Bank", private: true },
            ];
          }
          return null;
        },
      };
      w.__event = (event: string, payload: any = null) =>
        heard[events[event]]?.({ event, id: 1, payload });
    },
    [start, on] as const,
  );
  await page.goto(DESKTOP);
  await expect(page.locator("main")).toContainText("Maya");
}
const calls = async (page: Page, op: string) =>
  ((await page.evaluate("window.__calls")) as Call[]).filter(
    (c) => c.op === op,
  );
const now = (page: Page, call: object | null) =>
  page.evaluate((call) => {
    const w = window as any;
    w.__snapshot.call.now = call;
    w.__event("call");
  }, call);
const text = (o: object) => [0, ...new TextEncoder().encode(JSON.stringify(o))];
const say = (page: Page, bytes: number[], own = false) =>
  page.evaluate(
    (b) => (window as any).__page(b),
    [bytes[0] + (own ? 4 : 0), ...bytes.slice(1)],
  );
/** One picture of 70 by 65 points in one color, exact: four tiles. */
const exact = (after: number, [r, g, b]: number[]) => {
  const [w, h] = [70, 65];
  const out = [2, 0, 0, 0, after, 0, w, 0, h, 0, 4];
  for (const [i, n] of [64 * 64, 6 * 64, 64, 6].entries())
    out.push(0, i, ...Array(n).fill([r, g, b, 255]).flat());
  return out;
};
const point = (page: Page, x: number, y: number) =>
  page.evaluate(
    ([x, y]) => [
      ...document
        .querySelector<HTMLCanvasElement>(".glass canvas")!
        .getContext("2d")!
        .getImageData(x, y, 1, 1).data,
    ],
    [x, y],
  );

test("off by default, and then nothing of it is there, asked or heard", async ({
  page,
}) => {
  await launch(page, false);
  await expect(page.getByRole("button", { name: /^Call / })).toHaveCount(0);
  const heard = (await calls(page, "listen")).map((c) => c.value);
  expect(heard).not.toContain("call");
  await page.getByRole("button", { name: "Settings" }).click();
  const toggle = page.getByRole("checkbox", { name: "Calls" });
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  expect(JSON.parse((await calls(page, "module"))[0].value)).toEqual({
    name: "interact",
    on: true,
  });
  await page.getByRole("button", { name: "Close" }).click();
  // The computer can be called; a phone calls itself.
  await expect(page.getByRole("button", { name: "Call Maya" })).toBeVisible();
  await expect(page.getByRole("button", { name: /^Call / })).toHaveCount(1);
  // On, nothing looks at the screen or listens either.
  for (const op of ["look", "call-windows", "call"])
    expect(await calls(page, op)).toEqual([]);
});

test("calls are allowed for each person, and only while they are on", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Manage" }).click();
  const box = page
    .locator("label", { hasText: /^Calls$/ })
    .locator("input")
    .first();
  await expect(box).toBeChecked();
  await box.evaluate((e: HTMLInputElement) => e.click());
  expect(JSON.parse((await calls(page, "people"))[0].value)).toEqual({
    do: "permission",
    person: "Maya",
    perm: "interact",
    on: false,
  });
  await page.evaluate(() => delete (window as any).__snapshot.call);
  await expect(page.locator("label", { hasText: /^Calls$/ })).toHaveCount(0);
  const people = start.people.people as any;
  expect(callable(people, new Set(), MAYA)).toBe(true);
  expect(callable(people, new Set([MAYA]), MAYA)).toBe(false);
  expect(callable(people, new Set(), PHONE)).toBe(false);
  expect(
    callable([person(MAYA, "M", "computer", false)] as any, new Set(), MAYA),
  ).toBe(false);
});

test("a call is answered, muted and ended here, above a dialog too", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Call Maya" }).click();
  expect((await calls(page, "call"))[0].value).toBe(MAYA);
  await page.getByRole("button", { name: "Settings" }).click();
  await now(page, { ...talking, incoming: true, state: "ringing" });
  const bar = page.getByRole("dialog").getByRole("alert", { name: "Call" });
  await expect(bar).toContainText("Maya is calling");
  await expect(bar.getByRole("button", { name: "Decline" })).toBeVisible();
  await bar.getByRole("button", { name: "Answer" }).click();
  await page.getByRole("button", { name: "Close" }).click();
  const here = page.getByRole("status", { name: "Call" });
  await expect(here).toContainText("Talking with Maya");
  await here.getByRole("button", { name: "Mute" }).click();
  await expect(here).toContainText("You are muted");
  expect((await calls(page, "call-mute"))[0].value).toBe("on");
  await now(page, { ...talking, weak: true });
  await expect(here).toContainText("The connection is weak");
  await here.getByRole("button", { name: "Hang up" }).click();
  await expect(here).toHaveCount(0);
  await now(page, { ...talking, state: "ended", why: "off" });
  await expect(here).toContainText(
    "Calls are off on Maya. Turn them on there first.",
  );
  await here.getByRole("button", { name: "Dismiss" }).click();
  await expect(here).toHaveCount(0);
});

test("a private window is shown only after a second yes", async ({ page }) => {
  await launch(page);
  await now(page, talking);
  await page.getByRole("button", { name: "Show a window" }).click();
  const dialog = page.getByRole("dialog", { name: "Show a window" });
  await expect(dialog).toContainText("Private unless you say so");
  // What a private one is called stays out of sight as well.
  await expect(dialog).not.toContainText("Bank");
  await dialog.getByRole("button", { name: /Safari/ }).click();
  expect(await calls(page, "call-share")).toEqual([]);
  await expect(dialog).toContainText("Maya will see everything in this window");
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/interact-private.png`,
    });
  await dialog.getByRole("button", { name: "Show it" }).click();
  await expect(dialog).toHaveCount(0);
  expect(JSON.parse((await calls(page, "call-share"))[0].value)).toEqual({
    window: 2,
    private: true,
  });
  const bar = page.getByRole("status", { name: "Call" });
  await expect(bar).toContainText("Maya sees your Safari window");
  // It shows here what they see, and what they point at, which fades.
  await expect.poll(async () => (await calls(page, "look")).length).toBe(1);
  await say(page, text({ say: "open", app: "Safari", title: "Bank" }), true);
  await say(page, exact(0, [1, 2, 3]), true);
  await expect(page.getByRole("img", { name: "What they see" })).toBeVisible();
  await say(
    page,
    text({ say: "mark", x: 32768, y: 32768, ink: false, begins: true }),
    true,
  );
  const inked = () =>
    page.evaluate(() => {
      const c = document.querySelector<HTMLCanvasElement>(".marks")!;
      const all = c
        .getContext("2d")!
        .getImageData(0, 0, c.width, c.height).data;
      return all.some((v, i) => i % 4 === 3 && v > 0);
    });
  await expect.poll(inked).toBe(true);
  await page.waitForTimeout(1500);
  expect(await inked()).toBe(true);
  await expect.poll(inked, { timeout: 4000 }).toBe(false);
  await say(page, text({ say: "hidden", on: true }), true);
  await expect(page.locator("main")).toContainText("they see nothing");
  await bar.getByRole("button", { name: "Stop showing" }).click();
  await expect(page.getByRole("img", { name: "What they see" })).toHaveCount(0);
  expect(await calls(page, "call-blind")).toHaveLength(1);
});

test("why no window can be shown is one sentence", async ({ page }) => {
  await launch(page);
  await now(page, talking);
  await page.evaluate(
    () =>
      ((window as any).__blind =
        "Allow Bloop in System Settings, then open it again."),
  );
  await page.getByRole("button", { name: "Show a window" }).click();
  await expect(page.getByRole("dialog").getByRole("alert")).toContainText(
    "Allow Bloop in System Settings",
  );
});

test("their window is drawn point for point, and is a place for files", async ({
  page,
}) => {
  await launch(page);
  await now(page, { ...talking, watches: true });
  const picture = page.getByRole("region", { name: "Their window" });
  await expect(picture).toContainText("Waiting for the picture");
  await expect.poll(async () => (await calls(page, "look")).length).toBe(1);
  await say(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  await say(page, exact(4, [200, 30, 40]));
  await expect(picture).toContainText("main.rs");
  for (const [x, y] of [
    [0, 0],
    [69, 64],
    [66, 3],
  ])
    expect(await point(page, x, y)).toEqual([200, 30, 40, 255]);
  // Something older never takes its place, and something newer does.
  await say(page, exact(3, [0, 0, 0]));
  expect(await point(page, 0, 0)).toEqual([200, 30, 40, 255]);
  await say(page, exact(5, [9, 9, 9]));
  expect(await point(page, 69, 64)).toEqual([9, 9, 9, 255]);
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/interact-watch.png`,
    });

  // Pointing goes to them, from 0 to 65535 across the picture.
  await picture.getByRole("button", { name: "Draw" }).click();
  const box = (await page.locator(".glass canvas").first().boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width + 50, box.y + box.height / 2, {
    steps: 4,
  });
  await page.mouse.up();
  await expect
    .poll(async () => (await calls(page, "call-point")).length)
    .toBeGreaterThan(1);
  const marks = (await calls(page, "call-point")).map((c) =>
    JSON.parse(c.value),
  );
  expect(marks[0]).toMatchObject({ say: "mark", ink: true, begins: true });
  expect(Math.abs(marks[0].x - 32768)).toBeLessThan(1500);
  expect(marks.at(-1)).toMatchObject({ begins: false, x: 65535 });

  // Files go there as any others do.
  expect(await picture.getAttribute("data-peer")).toBe(MAYA);
  await page.evaluate(
    ([x, y]) => {
      const position = { x: x * devicePixelRatio, y: y * devicePixelRatio };
      const w = window as any;
      w.__event("tauri://drag-over", { position });
      w.__event("tauri://drag-drop", { position, paths: ["/a/logo.png"] });
    },
    [box.x + 5, box.y + 5],
  );
  await expect.poll(async () => (await calls(page, "send")).length).toBe(1);
  await picture.getByRole("button", { name: "Send files" }).click();
  await expect.poll(async () => (await calls(page, "send")).length).toBe(2);
  const sent = await calls(page, "send");
  expect(sent.map((c) => c.paths)).toEqual([["/a/logo.png"], ["/a/plan.pdf"]]);
  expect(sent.every((c) => c.value.startsWith(MAYA))).toBe(true);

  // A weak line: the voice first, and it says so.
  await say(page, text({ say: "mode", mode: "voice-only" }));
  await expect(picture).toContainText(
    "The picture is paused so that you can keep talking.",
  );
  await say(page, text({ say: "mode", mode: "moving" }));
  await expect(picture).not.toContainText("paused");
  // Why it ended is said, unless somebody simply ended it.
  await say(page, text({ say: "over", why: "over" }));
  await expect(page.locator("main").getByRole("alert")).toHaveCount(0);
  await say(page, text({ say: "over", why: "gone" }));
  await expect(page.locator("main").getByRole("alert")).toContainText(
    "That window was closed. Choose another one.",
  );
  await page.getByRole("button", { name: "Dismiss" }).click();
  await say(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  // Nothing private stays on the page.
  await say(page, text({ say: "hidden", on: true }));
  await expect(picture).toContainText("Something private is open there");
  expect(
    await page.evaluate(
      () => document.querySelector<HTMLCanvasElement>(".glass canvas")!.width,
    ),
  ).toBe(0);
});

/** A decoder in the page's place: Chromium for the checks has none. */
const decoder = (works: boolean) => `
  window.__decoded = [];
  window.__configured = [];
  window.VideoDecoder = class {
    state = "unconfigured";
    constructor(to) { this.to = to; }
    configure(c) { window.__configured.push(c.codec); this.state = "configured"; }
    decode(chunk) {
      window.__decoded.push([chunk.type, chunk.timestamp]);
      if (!${works}) { this.state = "closed"; return queueMicrotask(() => this.to.error(new Error("no"))); }
      const c = new OffscreenCanvas(70, 65);
      const pen = c.getContext("2d");
      pen.fillStyle = "rgb(0,0," + chunk.timestamp + ")";
      pen.fillRect(0, 0, 70, 65);
      this.to.output(new VideoFrame(c, { timestamp: chunk.timestamp }));
    }
    close() { this.state = "closed"; }
  };
  window.EncodedVideoChunk = class { constructor(c) { Object.assign(this, c); } };`;
/** Picture `n`: the tiles in `bits` are not exact yet. */
const moving = (n: number, anew: boolean, bits: number) => [
  ...[1, 0, 0, 0, n, anew ? 1 : 0, 0, 70, 0, 65, bits],
  ...(anew ? [0, 0, 0, 1, 0x67, 0x42, 0xe0, 0x1f, 9] : [0, 0, 0, 1, 0x41, 9]),
];

test("what moves is drawn only where nothing newer or exact is", async ({
  page,
}) => {
  await page.addInitScript(decoder(true));
  await launch(page);
  await now(page, { ...talking, watches: true });
  await expect.poll(async () => (await calls(page, "look")).length).toBe(1);
  await say(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  // Nothing can begin with a picture that needs one before it.
  await say(page, moving(1, false, 15));
  await say(page, moving(2, true, 15));
  await expect
    .poll(() => page.evaluate("window.__decoded"))
    .toEqual([["key", 2]]);
  expect(await page.evaluate("window.__configured")).toEqual(["avc1.42e01f"]);
  expect((await point(page, 0, 0))[2]).toBe(2);
  await say(page, exact(2, [200, 0, 0]));
  expect((await point(page, 0, 0)).slice(0, 3)).toEqual([200, 0, 0]);
  // The next one moved only in the second tile.
  await say(page, moving(3, false, 2));
  await expect.poll(async () => (await point(page, 66, 3))[2]).toBe(3);
  expect((await point(page, 0, 0)).slice(0, 3)).toEqual([200, 0, 0]);
});

test("a decoder that cannot do it is not asked for ever", async ({ page }) => {
  await page.addInitScript(decoder(false));
  await launch(page);
  await now(page, { ...talking, watches: true });
  await expect.poll(async () => (await calls(page, "look")).length).toBe(1);
  await say(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  for (let n = 1; n < 12; n++) {
    await say(page, moving(n, true, 15));
    await page.waitForTimeout(20);
  }
  expect(((await page.evaluate("window.__decoded")) as []).length).toBe(3);
  expect((await calls(page, "call-point")).length).toBeLessThanOrEqual(3);
  await expect(page.locator("main")).toContainText("What stands still appears");
  await say(page, exact(12, [7, 8, 9]));
  expect(await point(page, 0, 0)).toEqual([7, 8, 9, 255]);
});

test("everything said about calls and windows is plain", () => {
  const all = [
    whyEnded("no-sound", "Maya", "computer"),
    weakWords("still", true),
    weakWords("voice-only", true),
    weakWords("voice-only", false),
    ...[
      "person",
      "behind",
      "hands-not-allowed",
      "private",
      "gone",
      "failed",
    ].map((w) => heldWords(w, "Maya")),
    ...[
      "gone",
      "private",
      "screen-not-allowed",
      "no-screen",
      "busy",
      "expired",
      "killed",
      "revoked",
      "lost",
      "failed",
    ].map((w) => overWords(w, "Maya")),
  ];
  for (const said of all) {
    expect(said).toMatch(/^[A-Z].*\.$/);
    expect(said).not.toMatch(
      /ticket|relay|safety ID|peer|endpoint|manifest|node\b|lease|H\.264/i,
    );
  }
  expect(
    overWords("over", "Maya") +
      heldWords("", "Maya") +
      weakWords("moving", true),
  ).toBe("");
});

test("an update that has to come first leaves a call its buttons, and waits for it", async ({
  page,
}) => {
  await launch(page);
  await now(page, talking);
  await page.evaluate(() => {
    const w = window as any;
    w.__snapshot.update = {
      phase: "ready",
      version: "9.0.0",
      required: true,
      done: 1,
      total: 1,
      error: "",
    };
    w.__event("call");
  });
  const install = page.getByRole("button", { name: "Update and restart" });
  await expect(install).toBeDisabled();
  await expect(page.getByText("Hang up to update.")).toBeVisible();
  const bar = page.getByRole("status", { name: "Call" });
  await expect(bar).toContainText("Talking with Maya");
  // What opens a dialog has no place beside it.
  await expect(bar.getByRole("button", { name: "Show a window" })).toHaveCount(
    0,
  );
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/update-in-call.png`,
    });
  await bar.getByRole("button", { name: "Hang up" }).click();
  expect(await calls(page, "call-end")).toHaveLength(1);
  await expect(install).toBeEnabled();
});

test("a window in a voice room goes to everybody, and theirs comes here", async ({
  page,
}) => {
  await launch(page);
  const room = (more = {}) =>
    page.evaluate((more) => {
      const w = window as any;
      w.__snapshot.call = {
        now: null,
        room: {
          group: "g:1",
          open: true,
          why: null,
          muted: false,
          deaf: false,
          mic: true,
          speaking: [],
          seats: [],
          shares: null,
          picture: "moving",
          watches: null,
          ...more,
        },
      };
      w.__event("call");
    }, more);
  await room({ open: false });
  const bar = page.getByRole("status", { name: "Voice room" });
  await expect(bar).toContainText("Opening the microphone");
  const show = bar.getByRole("button", { name: "Show a window" });
  await expect(show).toHaveCount(0);
  await room();
  await show.click();
  const dialog = page.getByRole("dialog", { name: "Show a window" });
  await expect(dialog).toContainText("Everybody in the room sees only");
  await dialog.getByRole("button", { name: /Safari/ }).click();
  await expect(dialog).toContainText("Everybody in the room will see");
  await dialog.getByRole("button", { name: "Show it" }).click();
  await expect(dialog).toHaveCount(0);
  await expect
    .poll(async () => (await calls(page, "call-share")).length)
    .toBe(1);

  await room({ shares: "Safari" });
  await expect(bar).toContainText("Everybody here sees your Safari window");
  const mine = page.getByRole("region", { name: "What they see" });
  await expect(mine).toContainText("Everybody sees this");
  // Files for all of them go into the conversation, not to somebody by chance.
  await expect(mine.getByRole("button", { name: "Send files" })).toHaveCount(0);
  await expect.poll(async () => (await calls(page, "look")).length).toBe(1);

  // Somebody else shows one instead: the same page goes on with it.
  await room({ watches: MAYA });
  const theirs = page.getByRole("region", { name: "Their window" });
  await expect(theirs).toContainText("Waiting for the picture");
  await say(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  await say(page, exact(4, [200, 30, 40]));
  await expect(theirs).toContainText("main.rs");
  expect(await point(page, 0, 0)).toEqual([200, 30, 40, 255]);
  expect(await calls(page, "look")).toHaveLength(1);
  expect(await calls(page, "call-blind")).toHaveLength(0);
  await theirs.getByRole("button", { name: "Send files" }).click();
  await expect.poll(async () => (await calls(page, "send")).length).toBe(1);
  expect((await calls(page, "send"))[0].value.startsWith(MAYA)).toBe(true);
  await say(page, text({ say: "over", why: "gone" }));
  await expect(page.locator("main").getByRole("alert")).toContainText(
    "That window was closed",
  );
  await page.getByRole("button", { name: "Dismiss" }).click();

  await room({ shares: "Safari" });
  await bar.getByRole("button", { name: "Stop showing" }).click();
  await expect
    .poll(async () => (await calls(page, "call-unshare")).length)
    .toBe(1);
  await room();
  await expect
    .poll(async () => (await calls(page, "call-blind")).length)
    .toBe(1);
});
