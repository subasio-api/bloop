// Bloop Reach on the computer: off shows nothing, allowing takes a click here,
// and while anything is allowed every screen says so and can stop it.
import { expect, test, type Page } from "@playwright/test";
import { command, connecting, reachable } from "../../ui/reach-view.tsx";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const PHONE = "cd".repeat(32);
const FRIEND = "ab".repeat(32);
const MAC = "ef".repeat(32);

const person = (id: string, name: string, tier: string, kind: string) => ({
  id: name,
  name,
  color: "",
  notes: "",
  root: null,
  root_claim: null,
  tier,
  perms: {},
  effective: {},
  offered: {},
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
});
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
  modules: ["message", "reach"],
  people: {
    alerts: [],
    hold_total: 0,
    people: [
      person(PHONE, "My phone", "own", "phone"),
      person(MAC, "Laptop", "own", "computer"),
      person(FRIEND, "Maya’s phone", "trusted", "phone"),
    ],
  },
  prefs: {
    light: true,
    offline: false,
    trusted: [PHONE, MAC],
    login: false,
    saved: { [PHONE]: "My phone", [MAC]: "Laptop", [FRIEND]: "Maya’s phone" },
    phones: [PHONE, FRIEND],
    modules: {} as Record<string, boolean>,
  },
};
type Call = { op: string; value: string };

/** A window whose core does what the real one does with these requests. */
async function launch(page: Page) {
  await page.addInitScript((snapshot: any) => {
    const w = window as any;
    w.__calls = [];
    w.__ends = {};
    // As the core sends to a page: numbered, one after another.
    const sent = new Map<number, number>();
    w.__say = (on: { id: number }, message: unknown) => {
      const index = sent.get(on.id) ?? 0;
      sent.set(on.id, index + 1);
      w.__told[on.id]({ message, index });
    };
    w.__snapshot = snapshot;
    w.isTauri = true;
    w.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main", windowLabel: "main" },
      },
      transformCallback: (f: unknown) => {
        w.__told ??= [];
        w.__told.push(f);
        return w.__told.length - 1;
      },
      invoke: async (cmd: string, args: any = {}) => {
        if (cmd.startsWith("reach_")) {
          w.__calls.push({ op: cmd, value: JSON.stringify(args) });
          if (cmd === "reach_screen")
            return new Promise((over) => {
              w.__screen = args.on;
              w.__over = over;
            });
          if (cmd === "reach_screen_end") return w.__over("closed");
          // What goes on stays open until the page wants no more.
          const over = new Promise<void>((ok) => {
            if (cmd === "reach_ask") w.__ends[args.stream] = ok;
          });
          const answer = w.__answers?.[args.ask?.ask];
          if (answer) w.__say(args.on, answer);
          if (["hello", "events", "look"].includes(args.ask?.ask)) await over;
          if (cmd === "reach_leave") w.__ends[args.stream]?.();
          if (cmd === "reach_sign") return w.__signs();
          return cmd === "reach_ask" ? "done" : cmd === "reach_key" ? {} : null;
        }
        if (cmd !== "command") {
          if (args.event) w.__calls.push({ op: "listen", value: args.event });
          return 1;
        }
        const { op, value } = args;
        if (op === "snapshot") return structuredClone(w.__snapshot);
        w.__calls.push({ op, value });
        const s = w.__snapshot;
        const until = Date.now() + 3600_000;
        if (op === "module") {
          const { name, on } = JSON.parse(value);
          s.prefs.modules[name] = on;
          if (name === "reach")
            s.reach = on
              ? { devices: [], shortcut: "⌃⌥⌘K", damaged: false }
              : undefined;
        }
        if (op === "pick") return ["/work/site"];
        if (op === "reach-allow") {
          const { id, may, folder } = JSON.parse(value);
          const lease = {
            id: may,
            may,
            until,
            folders: folder ? [folder] : [],
          };
          const d = s.reach.devices.find((d: any) => d.key === id);
          if (d) d.leases.push(lease);
          else
            s.reach.devices.push({
              key: id,
              leases: [lease],
              offer: null,
              approves: null,
              runs: [],
            });
        }
        if (op === "reach-screen") {
          const { id, yes } = JSON.parse(value);
          s.reach.devices.find((d: any) => d.key === id).screen = yes;
        }
        if (op === "reach-answer") {
          const d = s.reach.devices[0];
          if (JSON.parse(value).yes) d.approves = d.offer.origin;
          d.offer = null;
        }
        if (op === "reach-agent") {
          const what = JSON.parse(value).do;
          if (what === "allow")
            s.reach.agent = {
              phone: JSON.parse(value).id,
              name: "",
              state: "away",
              says: "",
              until,
              program: "/Applications/Bloop.app/Contents/MacOS/bloop",
            };
          else if (what === "end") s.reach.agent = null;
          else s.reach.agent.state = what === "pause" ? "paused" : "working";
        }
        if (op === "reach-stop") s.reach.devices = [];
        if (op === "reach-end")
          s.reach.devices = s.reach.devices.filter((d: any) => d.key !== value);
        return null;
      },
    };
  }, start);
  await page.goto(DESKTOP);
  await expect(page.locator("main")).toContainText("My phone");
}
const calls = async (page: Page, op: string) =>
  ((await page.evaluate("window.__calls")) as Call[]).filter(
    (c) => c.op === op,
  );

test("Reach is off, and then nothing of it is on the main window", async ({
  page,
}) => {
  await launch(page);
  await expect(page.locator("main")).not.toContainText("Reach");
  expect((await calls(page, "listen")).map((c) => c.value)).not.toContain(
    "reach",
  );
  await page.getByRole("button", { name: "Settings" }).click();
  const toggle = page.getByRole("checkbox", { name: "Reach" });
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  expect((await calls(page, "module")).map((c) => JSON.parse(c.value))).toEqual(
    [{ name: "reach", on: true }],
  );
  await page.getByRole("button", { name: "Close" }).click();
  // On, and still nothing is allowed: a way in for the own devices alone.
  await expect(page.getByRole("button", { name: /^Reach for/ })).toHaveCount(2);
  await expect(page.getByText("Reach is live")).toHaveCount(0);
});

test("allowing, approving and stopping, with the sign on every screen", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  const dialog = page.getByRole("dialog", { name: "Reach for My phone" });
  await expect(dialog).toContainText("My phone is allowed nothing");
  await expect(dialog).toContainText("⌃⌥⌘K");
  await dialog.getByRole("button", { name: "Allow My phone" }).click();
  await expect(dialog).toContainText("until you turn it off");
  // Allowed, but locked on the phone: nothing can happen here yet.
  await expect(page.getByText("Reach is live")).toHaveCount(0);
  await dialog.getByText("Use Claude Code or another agent").click();
  await dialog.getByRole("button", { name: "Choose a folder" }).click();
  await expect(dialog).toContainText("In /work/site");
  expect(
    (await calls(page, "reach-allow")).map((c) => JSON.parse(c.value)),
  ).toEqual([
    { id: PHONE, may: "all" },
    { id: PHONE, may: "run", minutes: 15, folder: "/work/site" },
  ]);
  // The sign is above the dialog too, with the way to end it all.
  await expect(dialog.getByText("Reach is live")).toBeVisible();

  await page.evaluate(() => {
    const s = (window as any).__snapshot.reach.devices[0];
    s.offer = {
      kind: "passkey",
      id: "key1",
      origin: "https://subasio-api.github.io",
    };
    s.runs = [
      {
        id: "r1",
        words: ["/usr/bin/git", "log", "a b"],
        folder: "/work/site",
        began: Date.now(),
        state: "running",
        code: null,
      },
    ];
  });
  const question = dialog.getByRole("alert");
  await expect(question).toContainText("Is this My phone?");
  await expect(dialog).toContainText('git log "a b"');
  await expect(dialog).toContainText("1 command running");
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/reach-dialog.png`,
    });
  await question.getByRole("button", { name: "Allow" }).click();
  await expect(question).toHaveCount(0);
  expect(JSON.parse((await calls(page, "reach-answer"))[0].value)).toEqual({
    id: PHONE,
    key: "key1",
    yes: true,
  });
  await dialog.getByRole("button", { name: "Stop", exact: true }).click();
  expect((await calls(page, "reach-run-stop"))[0].value).toBe("r1");
  await dialog.getByRole("button", { name: "Close" }).click();

  const sign = page.getByRole("status", { name: "Reach is live" });
  await expect(sign).toContainText("My phone can approve what an agent does");
  await page.evaluate(() => {
    (window as any).__snapshot.reach.devices[0].open = true;
  });
  await expect(sign).toContainText("My phone can use this computer now");
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/reach-main.png`,
    });
  await sign.getByRole("button", { name: "Stop now" }).click();
  await expect(sign).toHaveCount(0);
  expect(await calls(page, "reach-stop")).toHaveLength(1);
});

test("an agent can be let in once the phone approves, and stopped at once", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  const dialog = page.getByRole("dialog", { name: "Reach for My phone" });
  const part = dialog.getByRole("region", { name: "Let an agent help" });
  await dialog.getByText("Use Claude Code or another agent").click();
  await dialog.getByRole("button", { name: "Choose a folder" }).click();
  await expect(dialog).toContainText("In /work/site");
  // Nobody could say yes for it yet.
  await expect(part).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).__snapshot.reach.devices[0].approves = "https://x";
  });
  await part.getByRole("button", { name: "Let an agent help" }).click();
  await expect(part).toContainText("No agent is here yet");
  await expect(part).toContainText(
    'claude mcp add --scope user bloop -- "/Applications/Bloop.app/Contents/MacOS/bloop" --pilot',
  );
  await part.getByRole("button", { name: "Copy for Codex" }).click();
  expect((await calls(page, "copy"))[0].value).toMatch(/^codex mcp add bloop/);
  const sign = dialog.getByRole("status", { name: "Reach is live" });
  await expect(sign.getByRole("button", { name: "Take over" })).toHaveCount(0);

  await page.evaluate(() => {
    Object.assign((window as any).__snapshot.reach.agent, {
      name: "claude-code",
      state: "working",
      says: "<b>Fixing</b> the tests",
    });
  });
  await expect(part).toContainText("claude-code is here");
  await expect(part).toContainText("<b>Fixing</b> the tests");
  await expect(sign).toContainText("claude-code is working here");
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/agent-dialog.png`,
    });
  const run = (state: string) =>
    page.evaluate((state) => {
      const { agent } = (window as any).__snapshot.reach;
      const began = Date.now();
      agent.runs = state ? [{ id: "r1", program: "sleep", began, state }] : [];
    }, state);
  await run("running");
  await expect(sign).toContainText("1 command running");
  await expect(part).toContainText("Running since");
  const stop = part.getByRole("button", { name: "Stop", exact: true });
  await stop.click();
  expect((await calls(page, "reach-run-stop"))[0].value).toBe("r1");

  // It is not called stopped while its program still runs.
  await sign.getByRole("button", { name: "Take over" }).click();
  await run("stopping");
  await expect(sign).toContainText("claude-code is being stopped");
  await expect(part).toContainText("Stopping what claude-code runs");
  await expect(stop).toBeDisabled();
  await run("");
  await expect(stop).toHaveCount(0);
  await expect(part).toContainText("claude-code waits for you");
  await expect(sign).toContainText("waits until you let it go on");
  await part.getByRole("button", { name: "Let it go on" }).click();
  await part.getByRole("button", { name: "End for the agent" }).click();
  await expect(
    part.getByRole("button", { name: "Let an agent help" }),
  ).toBeVisible();
  expect(
    (await calls(page, "reach-agent")).map((c) => JSON.parse(c.value)),
  ).toEqual([
    { do: "allow", id: PHONE },
    { do: "pause" },
    { do: "resume", id: PHONE },
    { do: "end", id: PHONE },
  ]);
});

test("what an agent has to start is quoted for each of them", () => {
  const program = "C:\\Program Files\\Bloop\\bloop.exe";
  const all = Object.fromEntries(connecting(program));
  expect(JSON.parse(all.OpenCode).mcp.bloop.command).toEqual([
    program,
    "--pilot",
  ]);
  expect(all.Codex).toBe(`codex mcp add bloop -- "${program}" --pilot`);
});

const now = {
  folder: "/Users/ada/site",
  home: "/Users/ada",
  system: "macos",
  shell: "zsh",
  task: null,
  model: {
    state: "ready",
    name: "qwen3.5:4b",
    there: [{ name: "qwen3.5:4b", size: 3.3e9, license: "Apache 2.0" }],
    offers: [],
    got: [0, 0],
    free: 1e11,
    trouble: "",
    boxed: true,
  },
};
const block = (id: string, order: number, more: object) => ({
  id,
  order,
  kind: "run",
  state: "ended",
  text: "",
  began: 1000,
  until: 2500,
  ...more,
});
const events = {
  say: "events",
  book: "b",
  now,
  events: [
    block("t", 1, {
      kind: "asked",
      text: "Which files are the largest here?",
      more: "normal",
    }),
    block("a", 2, { of: "t", text: "du -sh * | sort -h", code: 0 }),
    block("s", 3, { kind: "says", of: "t" }),
  ]
    .map((block) => ({ event: "block", block }) as object)
    .concat([
      { event: "out", id: "a", at: 0, text: "4.0K a.txt\n1.2G movie.mov\n" },
      { event: "out", id: "s", at: 0, text: "The largest is `movie.mov`." },
    ])
    .map((e, i) => ({ seq: i + 1, ...e })),
};
const place = async (page: Page, answers: object) => {
  await launch(page);
  await page.evaluate((a) => ((window as any).__answers = a), answers);
  await page
    .getByRole("navigation")
    .getByRole("button", { name: "Reach" })
    .click();
  await page.getByRole("button", { name: "Turn on Reach" }).click();
};

test("this computer is told what to do right here, without a lock", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 760 });
  await place(page, {
    events,
    say: { say: "started", run: "x" },
    command: { say: "asks", line: "rm movie.mov", why: "deletes" },
  });
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/reach-place.png`,
    });
  await page.getByRole("button", { name: "Open this computer" }).click();
  const room = page.getByRole("region", { name: "Reach This computer" });
  await expect(room).toContainText("movie.mov");
  await expect(room.getByText(/locked/)).toHaveCount(0);
  await room.getByLabel("What should be done?").fill("Open Calculator");
  await room.getByRole("button", { name: "Ask", exact: true }).click();
  const last = JSON.parse((await calls(page, "reach_ask")).at(-1)!.value);
  expect(last).toMatchObject({
    id: "",
    ask: { ask: "say", text: "Open Calculator", mode: "normal", net: false },
  });
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/reach-room.png`,
    });
  // A question shows its buttons without scrolling, also in the smallest window.
  await page.setViewportSize({ width: 900, height: 600 });
  await room.getByRole("tab", { name: "Command" }).click();
  for (const above of [0, 60, 120, 180, 240, 300]) {
    await page.evaluate((above) => {
      const banner =
        document.querySelector("#above") ?? document.createElement("div");
      banner.id = "above";
      (banner as HTMLElement).style.height = `${above}px`;
      document.querySelector("main")!.prepend(banner);
      scrollTo(0, 0);
    }, above);
    await room
      .getByLabel("Command", { exact: true })
      .last()
      .fill("rm movie.mov");
    await room.getByRole("button", { name: "Run", exact: true }).click();
    await expect(
      room.getByRole("button", { name: "Run it" }),
      `${above} above`,
    ).toBeInViewport({ ratio: 1 });
    await room.getByRole("button", { name: "Don’t run" }).click();
  }
  await room.getByRole("button", { name: "Back" }).click();
  await expect(
    page.getByRole("button", { name: "Open this computer" }),
  ).toBeVisible();
});

test("another computer opens once the person said here that it is them", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 760 });
  const lease = { id: "l1", may: "all", until: 0, folders: [] };
  const card = { host: MAC, peer: "k", opens: "session", nonce: "n" };
  await place(page, {
    hello: {
      say: "allowed",
      leases: [lease],
      approves: "yes",
      runs: [],
      notices: [],
    },
    events: { say: "no", why: "locked" },
    "unlock-card": { say: "card", card },
    unlock: { say: "done" },
  });
  await page.getByRole("button", { name: "Open Laptop" }).click();
  await expect(page.getByText("Laptop is locked")).toBeVisible();
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/reach-locked.png`,
    });
  // Not them: nothing is sent, and it says why.
  await page.evaluate(() => {
    const w = window as any;
    w.__signs = () => Promise.reject("That was not confirmed. Try again.");
  });
  const unlock = page.getByRole("button", { name: "Unlock Laptop" });
  await unlock.click();
  await expect(page.getByRole("alert")).toContainText("not confirmed");
  const asked = async () =>
    (await calls(page, "reach_ask")).map((c) => JSON.parse(c.value).ask.ask);
  expect(await asked()).not.toContain("unlock");
  await page.evaluate((events) => {
    const w = window as any;
    w.__signs = () => ({ signed: true });
    w.__answers.events = events;
  }, events);
  await unlock.click();
  await expect(
    page.getByRole("region", { name: "Reach Laptop" }),
  ).toContainText("movie.mov");
  const signed = (await calls(page, "reach_sign")).at(-1)!;
  expect(JSON.parse(signed.value)).toEqual({ id: MAC, card });
});

test("all of the screen is a yes of its own, asked with what it shows", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.evaluate(() => {
    (window as any).__snapshot.reach.screen = true;
  });
  const whole = { name: "The whole screen" };
  // Never a phone, whatever else it may do.
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  const phone = page.getByRole("dialog", { name: "Reach for My phone" });
  await phone.getByRole("button", { name: "Allow My phone" }).click();
  await expect(phone.getByRole("button", { name: /^Turn off/ })).toBeVisible();
  await expect(phone.getByRole("region", whole)).toHaveCount(0);
  await phone.getByRole("button", { name: "Close" }).click();

  await page.getByRole("button", { name: "Reach for Laptop" }).click();
  const dialog = page.getByRole("dialog", { name: "Reach for Laptop" });
  const part = dialog.getByRole("region", whole);
  await expect(part).toHaveCount(0);
  await dialog.getByRole("button", { name: "Allow Laptop" }).click();
  // Allowing the computer is not a yes to this, and it says why before asking.
  await expect(part).toContainText("private windows too");
  await expect(part).toContainText("password managers");
  expect(await calls(page, "reach-screen")).toHaveLength(0);
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/screen-allow.png`,
    });
  await part.getByRole("button", { name: "Allow the whole screen" }).click();
  await expect(part).toContainText("Laptop may see everything on this screen");
  await expect(dialog).not.toContainText("are never shown");

  await page.evaluate((id) => {
    const { devices } = (window as any).__snapshot.reach;
    const d = devices.find((d: any) => d.key === id);
    d.open = d.uses = true;
  }, MAC);
  await expect(
    dialog.getByRole("status", { name: "Reach is live" }),
  ).toContainText("Laptop sees and uses this whole computer now");
  await part.getByRole("button", { name: "Take it back" }).click();
  await expect(part).toContainText("private windows too");
  expect(
    (await calls(page, "reach-screen")).map((c) => JSON.parse(c.value)),
  ).toEqual([
    { id: MAC, yes: true },
    { id: MAC, yes: false },
  ]);
});

test("a computer is seen in a window of its own, and the page says how it goes", async ({
  page,
}) => {
  await page.setViewportSize({ width: 900, height: 760 });
  const hello = {
    say: "allowed",
    leases: [{ id: "l1", may: "all", until: 0, folders: [] }],
    approves: "yes",
    runs: [],
    notices: [],
  };
  const enter = async (more: object, sees: boolean) => {
    await place(page, { hello: { ...hello, ...more }, events });
    await page.evaluate((sees) => {
      (window as any).__snapshot.reach.sees = sees;
    }, sees);
    await page.getByRole("button", { name: "Open Laptop" }).click();
    await expect(
      page.getByRole("region", { name: "Reach Laptop" }),
    ).toContainText("movie.mov");
  };
  const part = page.getByRole("region", { name: "Whole screen" });
  // Neither where this computer can't show it, nor where that one can't.
  await enter({ screen: true }, false);
  await expect(part).toHaveCount(0);
  await enter({}, true);
  await expect(part).toHaveCount(0);
  // Not allowed there yet: how to, and no button that only fails.
  await enter({ screen: false }, true);
  await expect(part).toContainText("Allow the whole screen");
  await expect(part.getByRole("button")).toHaveCount(0);

  await enter({ screen: true }, true);
  await part.getByLabel("How it should look").selectOption("game");
  await part.getByLabel("Copy and paste").uncheck();
  // The conversation keeps its field in sight.
  await expect(page.getByLabel("What should be done?")).toBeInViewport({
    ratio: 1,
  });
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/screen-connect.png`,
    });
  await part.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(part.getByRole("status")).toContainText("Connecting…");
  // It may fill the screen, so how to leave is said before.
  await expect(part.getByRole("status")).toContainText(
    "Ctrl + Alt + Shift + F",
  );
  expect(
    JSON.parse((await calls(page, "reach_screen"))[0].value),
  ).toMatchObject({ id: MAC, mode: "game", sound: true, copies: false });
  const heard = (what: object) =>
    page.evaluate((what) => {
      const w = window as any;
      w.__say(w.__screen, what);
    }, what);
  await heard({ open: true });
  await expect(part.getByRole("status")).toContainText("window of its own");
  await heard({ open: true, person: true, shut: null });
  await expect(part.getByRole("status")).toContainText("Somebody is using");
  await heard({ open: true, person: false, shut: null, slow: true });
  await expect(part.getByRole("status")).toContainText("The two networks keep");
  await heard({ open: true, person: false, shut: null, slow: false });
  await heard({ delay: 38, uneven: null });
  await expect(part.getByRole("status")).toContainText("38 ms behind");
  await heard({ delay: 61, uneven: 22 });
  await expect(part.getByRole("status")).toContainText("A cable instead");
  await heard({ delay: 38, uneven: null });

  // It goes on when this page is left, and the page knows when one comes back.
  await page.getByRole("button", { name: "Back" }).click();
  await page.getByRole("button", { name: "Open Laptop" }).click();
  await expect(part.getByRole("status")).toContainText("window of its own");
  await part.getByRole("button", { name: "Disconnect" }).click();
  await expect(
    part.getByRole("button", { name: "Connect", exact: true }),
  ).toBeVisible();
  await expect(part.getByRole("alert")).toHaveCount(0);
  expect(await calls(page, "reach_screen_end")).toHaveLength(1);

  // Every other end says what it was, and what to do.
  for (const [why, open, says] of [
    ["away", false, /./],
    ["away", true, "The connection broke. Connect again."],
    ["screen-busy", false, "Another device uses that computer"],
    ["screen-broken", true, "Connect again"],
    ["no-whole-screen", false, "Turn its screen on"],
  ] as const) {
    await part.getByRole("button", { name: "Connect", exact: true }).click();
    if (open) await heard({ open: true });
    await page.evaluate((why) => (window as any).__over(why), why);
    await expect(part.getByRole("alert")).toContainText(says);
  }
});

test("turning Reach off closes its place and takes it all away", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  await page.evaluate(() => {
    delete (window as any).__snapshot.reach;
  });
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator("main")).not.toContainText("Reach for");
  await expect(page.getByRole("button", { name: /^Reach for/ })).toHaveCount(0);
});

test("a command is shown so that its words cannot be confused", () => {
  expect(command(["/usr/bin/git", "log", "--oneline"])).toBe(
    "git log --oneline",
  );
  expect(command(["/bin/sh", "-c", "a; b"])).toBe('sh -c "a; b"');
  expect(command(["/bin/echo", ""])).toBe('echo ""');
});

test("only a person's own device with nothing in doubt can be let in", () => {
  const people = start.people.people as any;
  expect(reachable(people, PHONE)).toBe(true);
  expect(reachable(people, MAC)).toBe(true);
  expect(reachable(people, FRIEND)).toBe(false);
  const doubt = structuredClone(people);
  doubt[0].devices[0].replaces = "x";
  expect(reachable(doubt, PHONE)).toBe(false);
  expect(reachable(undefined, PHONE)).toBe(false);
});
