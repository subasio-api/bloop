// Bloop Reach on the computer: off shows nothing, allowing takes a click here,
// and while anything is allowed every screen says so and can stop it.
import { expect, test, type Page } from "@playwright/test";
import { command, connecting, reachable } from "../../ui/reach-view.tsx";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const PHONE = "cd".repeat(32);
const FRIEND = "ab".repeat(32);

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
      person(FRIEND, "Maya’s phone", "trusted", "phone"),
    ],
  },
  prefs: {
    light: true,
    offline: false,
    trusted: [PHONE],
    login: false,
    saved: { [PHONE]: "My phone", [FRIEND]: "Maya’s phone" },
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
    w.__snapshot = snapshot;
    w.isTauri = true;
    w.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main", windowLabel: "main" },
      },
      transformCallback: () => 1,
      invoke: async (cmd: string, args: any = {}) => {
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
          const d = s.reach.devices[0];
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
  const toggle = page.getByRole("checkbox", { name: "Bloop Reach" });
  await expect(toggle).not.toBeChecked();
  await toggle.check();
  expect((await calls(page, "module")).map((c) => JSON.parse(c.value))).toEqual(
    [{ name: "reach", on: true }],
  );
  await page.getByRole("button", { name: "Close" }).click();
  // On, and still nothing is allowed: a way in for the own phone alone.
  await expect(page.getByRole("button", { name: /^Reach for/ })).toHaveCount(1);
  await expect(page.getByText("Reach is live")).toHaveCount(0);
});

test("allowing, approving and stopping, with the sign on every screen", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Bloop Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  const dialog = page.getByRole("dialog", { name: "Reach for My phone" });
  await expect(dialog).toContainText("My phone is allowed nothing");
  await expect(dialog).toContainText("⌃⌥⌘K");
  await dialog.getByRole("button", { name: "Allow", exact: true }).click();
  await expect(dialog).toContainText("Allowed until");
  await dialog
    .getByRole("button", { name: "Choose a folder and allow" })
    .click();
  await expect(dialog).toContainText("In /work/site");
  expect(
    (await calls(page, "reach-allow")).map((c) => JSON.parse(c.value)),
  ).toEqual([
    { id: PHONE, may: "look", minutes: 60 },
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
  await expect(question).toContainText("Let My phone approve commands?");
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
  await expect(sign).toContainText("My phone can ask to run commands here");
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
  await page.getByRole("checkbox", { name: "Bloop Reach" }).check();
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Reach for My phone" }).click();
  const dialog = page.getByRole("dialog", { name: "Reach for My phone" });
  const part = dialog.getByRole("region", { name: "Let an agent help" });
  await dialog
    .getByRole("button", { name: "Choose a folder and allow" })
    .click();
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

test("turning Reach off closes its place and takes it all away", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("checkbox", { name: "Bloop Reach" }).check();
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

test("only a person's own phone with nothing in doubt can be let in", () => {
  const people = start.people.people as any;
  expect(reachable(people, new Set(), PHONE)).toBe(true);
  expect(reachable(people, new Set([FRIEND]), FRIEND)).toBe(false);
  const doubt = structuredClone(people);
  doubt[0].devices[0].replaces = "x";
  expect(reachable(doubt, new Set(), PHONE)).toBe(false);
  expect(reachable(undefined, new Set([PHONE]), PHONE)).toBe(false);
});
