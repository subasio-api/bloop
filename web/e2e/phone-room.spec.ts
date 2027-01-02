// The conversation with a computer, on a stand-in engine: its lock, what happens
// there as blocks, a yes to exactly what is shown, and the model that is only there
// if the person wants it. With the real engine: reach-engine.spec.ts.
import { expect, test, type Page } from "@playwright/test";
import { plainText, Screen } from "../../ui/ansi.ts";
import { Room, type Block, type ModelNow } from "../../ui/room.ts";
import { exact } from "../../ui/exact.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const ID = "ab".repeat(32);
const ME = "5".repeat(64);
const ALL = "0a".repeat(16);
const HOME = "/Users/ada";
const TOLD = "test-book";

const hello = (more: object = {}) => ({
  say: "allowed",
  leases: [{ id: ALL, may: "all", until: 0, folders: [] }],
  approves: "yes",
  runs: [],
  notices: [],
  ...more,
});
const numbers = {
  say: "pulse",
  at: 1,
  cpu: 23.4,
  cores: 8,
  memory: [8e9, 16e9],
  disk: [100e9, 500e9],
  up: 93_600,
  busy: [{ name: "rustc", cpu: 180, memory: 2e9 }],
  windows: ["Finder", "Safari"],
};
const offers = [
  { name: "qwen3.5:9b", size: 6.6e9, license: "Apache 2.0" },
  { name: "qwen3.5:4b", size: 3.3e9, license: "Apache 2.0" },
];
const model = (more: Partial<ModelNow> = {}): ModelNow => ({
  state: "off",
  name: "",
  there: [],
  offers,
  got: [0, 0],
  free: 100e9,
  trouble: "",
  boxed: true,
  ...more,
});
const now = (more: object = {}) => ({
  folder: `${HOME}/site`,
  home: HOME,
  system: "macos",
  shell: "zsh",
  task: null,
  model: model(),
  ...more,
});
const block = (id: string, order: number, more: Partial<Block>): Block => ({
  id,
  order,
  kind: "run",
  state: "ended",
  text: "",
  began: 1000,
  until: 2500,
  ...more,
});
let seq = 0;
const events = (all: object[], more: object = {}) => ({
  say: "events",
  book: TOLD,
  events: all.map((e) => ({ seq: ++seq, ...e })),
  now: now(more),
});
const shown = (b: Block) => ({ event: "block", block: b });
const out = (id: string, text: string) => ({ event: "out", id, at: 0, text });

async function launch(page: Page, answers: object) {
  await page.addInitScript((id) => {
    localStorage.setItem(
      "bloop.devices",
      JSON.stringify([{ id, name: "Studio", route: "r1" }]),
    );
    localStorage.setItem("bloop.reach", '{"on":true}');
  }, ID);
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto(`${ORIGIN}mock-app.html`);
  await expect(page.getByText("Studio").first()).toBeVisible();
  await give(page, { hello: hello(), look: numbers, ...answers });
  await page.locator('[data-tab="reach"]').click();
  await page.getByRole("button", { name: "Reach Studio" }).click();
}
const give = (page: Page, a: object) =>
  page.evaluate(
    (a) => Object.assign((window as any).__mock.reach.answers, a),
    a,
  );
const tell = (page: Page, answer: object) =>
  page.evaluate((a) => (window as any).__mock.reach.say("events", a), answer);
const asks = async (page: Page, ask: string) =>
  (
    (await page.evaluate(() => (window as any).__mock.reach.asks)) as any[]
  ).filter((a) => a.ask === ask);
const shot = async (page: Page, name: string) => {
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({ path: `${process.env.BLOOP_SHOTS}/${name}.png` });
};
const asking = (page: Page) => page.getByLabel("What should be done?");

test("locked it shows nothing of the computer, and http can't open it", async ({
  page,
}) => {
  await launch(page, { events: { say: "no", why: "locked" } });
  const lock = page.getByRole("region", { name: "Locked" });
  await expect(lock).toContainText("Studio is locked");
  await expect(lock.getByRole("alert")).toContainText("needs the secure page");
  await expect(page.getByRole("button", { name: /Unlock/ })).toHaveCount(0);
  await expect(page.getByLabel("How it is doing")).toHaveCount(0);
  await expect(page.getByRole("log")).toHaveCount(0);
  expect(await asks(page, "look")).toEqual([]);
});

test("everything that happens is there as text, and stops when left", async ({
  page,
}) => {
  const evil = '<img src=x onerror="document.title=1">';
  await launch(page, {
    events: events([
      shown(block("a", 1, { text: `echo ${evil}`, code: 0 })),
      out("a", `${evil}\n10%\r100%\n\u202egnp.exe\n`),
      shown(block("b", 2, { text: "make", code: 2 })),
      shown(block("c", 3, { kind: "opened", text: "Calculator", more: "app" })),
    ]),
  });
  await expect(page.getByLabel("How it is doing")).toContainText("23%");
  const first = page.getByRole("article", { name: "Command" }).first();
  await expect(first.getByLabel("What it wrote")).toHaveText(
    `${evil}100%gnp.exe`,
  );
  await expect(page.locator("img")).toHaveCount(0);
  await expect(page.getByText("Failed with 2")).toBeVisible();
  await expect(page.getByText("Opened Calculator")).toBeVisible();
  // More of a block that is there already, after the page was hidden.
  await tell(page, events([shown(block("d", 4, { state: "running" }))]));
  await expect(page.getByText("Running")).toBeVisible();
  const ends = () => page.evaluate(() => (window as any).__mock.reach.ends);
  await page.getByRole("button", { name: "Back" }).click();
  expect(await ends()).toBe(1);
  const before = (await asks(page, "events")).length;
  await page.waitForTimeout(1500);
  expect((await asks(page, "events")).length).toBe(before);
});

test("a card for anything but what was typed is not shown", async ({
  page,
}) => {
  await launch(page, { events: events([]) });
  const card = (line: string) => ({
    host: ID,
    peer: ME,
    lease: ALL,
    nonce: "0c".repeat(32),
    made_at: 1,
    expires_at: 301,
    program: "/bin/zsh",
    program_hash: "0d".repeat(32),
    args: ["-lc", line],
    cwd: `${HOME}/site`,
  });
  const type = async (made: object) => {
    await give(page, {
      command: { say: "asks", line: "rm a", why: "deletes", card: made },
    });
    await page.getByLabel("Command", { exact: true }).fill("rm a");
    await page.getByRole("button", { name: "Run", exact: true }).click();
  };
  await type(card("rm -rf ~"));
  await expect(page.getByRole("alert")).toContainText("changed on the way");
  const sure = page.getByRole("group", { name: "Say yes or no" });
  await expect(sure).toHaveCount(0);
  // It is back, to be tried again.
  await expect(page.getByLabel("Command", { exact: true })).toHaveValue("rm a");
  await type(card("rm a"));
  await expect(sure).toContainText("rm a");
  await expect(sure).toContainText("~/site");
  await shot(page, "phone-sure");
  // Without https nobody can say yes, and nothing runs.
  await sure.getByRole("button", { name: "Run it" }).click();
  await expect(sure.getByRole("alert")).toContainText("Set up approving again");
  expect(await asks(page, "command-signed")).toEqual([]);
});

test("the AI is a download only after its size and price were shown", async ({
  page,
}) => {
  await launch(page, {
    events: events([]),
    model: { say: "done" },
  });
  // Commands work without it, and nothing was looked for.
  await expect(page.getByLabel("Command", { exact: true })).toBeVisible();
  await page.getByRole("tab", { name: "Ask" }).click();
  const setup = page.getByRole("region", { name: "AI" });
  await expect(setup).toContainText("needs no account");
  expect(await asks(page, "model")).toEqual([]);
  await setup.getByRole("button", { name: "See what it needs" }).click();
  await tell(page, events([], { model: model({ state: "missing" }) }));
  await expect(setup).toContainText("ollama.com");
  await expect(setup).toContainText("installs nothing itself");
  await tell(page, events([], { model: model({ state: "none" }) }));
  await expect(setup).toContainText("100.0 GB are free");
  await expect(setup).toContainText("Apache 2.0");
  await shot(page, "phone-model");
  await setup.getByRole("button", { name: "Download 6.6 GB" }).click();
  const getting = { state: "getting", name: "qwen3.5:9b" } as const;
  await tell(
    page,
    events([], { model: model({ ...getting, got: [3.3e9, 6.6e9] }) }),
  );
  await expect(setup.getByRole("progressbar")).toHaveJSProperty("value", 3.3e9);
  await setup.getByRole("button", { name: "Cancel" }).click();
  expect(
    (await asks(page, "model")).map(({ act, name }) => [act, name]),
  ).toEqual([
    ["look", ""],
    ["get", "qwen3.5:9b"],
    ["cancel", ""],
  ]);
});

test("a task shows each step, waits for a yes, and can be undone", async ({
  page,
}) => {
  const ready = model({
    state: "ready",
    name: "qwen3.5:4b",
    there: [offers[1]],
  });
  await launch(page, {
    events: events([], { model: ready }),
    say: { say: "started", run: "t" },
    refuse: { say: "done" },
    undo: { say: "done" },
    halt: { say: "done" },
  });
  await asking(page).fill("Tidy up my downloads");
  await page.getByLabel("How far it may go").selectOption("On its own");
  await page.getByLabel("Internet").check();
  await page.getByRole("button", { name: "Ask", exact: true }).click();
  await expect(asking(page)).toHaveValue("");
  expect((await asks(page, "say"))[0]).toMatchObject({
    text: "Tidy up my downloads",
    mode: "autonomous",
    net: true,
  });
  const task = block("t", 1, {
    kind: "asked",
    state: "running",
    text: "Tidy up my downloads",
    more: "autonomous",
    began: Date.now(),
    until: undefined,
  });
  await tell(
    page,
    events(
      [
        shown(task),
        shown(block("r", 2, { of: "t", text: "ls -la", code: 0 })),
        out("r", "a.zip\nb.zip\n"),
        shown(
          block("w", 3, {
            kind: "did",
            of: "t",
            text: "Changed list.txt",
            more: "-eggs\n+bread",
          }),
        ),
        shown(
          block("q", 4, {
            kind: "asks",
            of: "t",
            state: "waiting",
            text: "brew install wget",
            more: "You asked for wget",
          }),
        ),
      ],
      { model: ready, task: "t" },
    ),
  );
  const asked = page.getByRole("article", { name: "You asked" });
  await expect(asked).toContainText("Working");
  await expect(asked).toContainText("On its own");
  await page.getByText("Changed list.txt").click();
  await expect(page.locator(".rm-did .add")).toHaveText("+bread");
  await shot(page, "phone-task");
  await asked.getByRole("button", { name: "Stop" }).click();
  expect((await asks(page, "halt"))[0].block).toBe("t");
  const yes = page.getByRole("article", { name: "Needs your yes" });
  await expect(yes).toContainText("brew install wget");
  await yes.getByRole("button", { name: "Don’t" }).click();
  expect((await asks(page, "refuse"))[0].block).toBe("q");
  await tell(
    page,
    events(
      [
        shown({
          ...task,
          state: "ended",
          until: Date.now(),
          undo: true,
          changed: 1,
        }),
        shown(block("s", 5, { kind: "says", of: "t" })),
        out("s", "Done. See [this](https://evil.example) and `list.txt`."),
      ],
      { model: ready },
    ),
  );
  await expect(asked).toContainText("1 file changed");
  // Words of a model never become a link.
  await expect(page.locator(".rm a")).toHaveCount(0);
  await expect(page.locator(".rm-says code")).toHaveText("list.txt");
  await asked.getByRole("button", { name: "Undo this task" }).click();
  expect((await asks(page, "undo"))[0].block).toBe("t");
});

test("locking itself takes what was shown away", async ({ page }) => {
  await launch(page, {
    events: events([shown(block("a", 1, { text: "secret" }))]),
  });
  await expect(page.getByText("secret")).toBeVisible();
  await tell(page, { say: "no", why: "locked" });
  await expect(page.getByText("Studio is locked")).toBeVisible();
  await expect(page.getByText("secret")).toHaveCount(0);
});

test("a screen shows what a terminal would", () => {
  const of = (...pieces: string[]) => {
    const s = new Screen();
    pieces.forEach((p) => s.feed(p));
    return s.read();
  };
  expect(plainText(of("a\r\nb\nc"))).toBe("a\nb\nc");
  expect(plainText(of("1%\r50%\rdone"))).toBe("done");
  expect(plainText(of("one\ntwo\x1b[1A\x1b[2Kthree"))).toBe("   three\ntwo");
  expect(plainText(of("a\x1b]0;title\x07b\x1b(Bc"))).toBe("abc");
  // Torn anywhere, a color is still one, and never letters.
  for (let i = 1; i < 12; i++) {
    const text = "x\x1b[1;31mred\x1b[0my";
    const line = of(text.slice(0, i), text.slice(i))[0];
    expect(line.map((s) => s.text)).toEqual(["x", "red", "y"]);
    expect(line[1].style).toMatchObject({ fg: "var(--ansi-red)", bold: true });
  }
  // What came later is what counts, however much there was.
  const much = new Screen();
  for (let i = 0; i < 5000; i++) much.feed(`${i}\n`);
  expect(much.read()).toHaveLength(2999);
  expect(plainText(much.read()).endsWith("4999")).toBe(true);
  expect(much.gone).toBeGreaterThan(0);
  // Not even a hostile number makes it work for long.
  expect(plainText(of("\x1b[999999999Bx\x1b[999999999Cy")).length).toBeLessThan(
    10_000,
  );
});

test("events count once, and another book starts over", () => {
  const room = new Room(
    {
      lease: "l",
      sentence: (w) => w,
      ask: async () => ({ say: "done" }),
      stream: () => new Promise(() => {}),
    },
    () => {},
  );
  const e = (seq: number, id: string, text: string) => ({
    seq,
    event: "out" as const,
    id,
    at: 0,
    text,
  });
  room.take("one", [e(1, "a", "x"), e(2, "a", "y")]);
  room.take("one", [e(2, "a", "y"), e(3, "a", "z")]);
  expect(room.out("a")).toBe("xyz");
  expect(room.outFrom("a", 1)).toEqual({ text: "yz", next: 3 });
  room.take("two", [e(1, "b", "new")]);
  expect([room.out("a"), room.out("b")]).toEqual(["", "new"]);
  room.end();
});

test("keys arrive in the order they were pressed", async () => {
  const sent: string[] = [];
  let busy = 0;
  const room = new Room(
    {
      lease: "l",
      sentence: (w) => w,
      ask: async (a: any) => {
        expect(++busy).toBe(1);
        await new Promise((ok) => setTimeout(ok, 5));
        busy--;
        sent.push(a.text);
        return { say: "done" };
      },
      stream: () => new Promise(() => {}),
    },
    () => {},
  );
  for (const c of "hello") room.type("t", c);
  await expect.poll(() => sent.join("")).toBe("hello");
  expect(sent.length).toBeLessThan(5);
  room.end();
});

test("no letter hides in a command that waits for a yes", () => {
  expect(exact("rm a\u202eb\u200bc\u00a0d")).toBe(
    "rm a\\u{202e}b\\u{200b}c\\u{a0}d",
  );
  expect(exact("echo ünö 日本\n\tx")).toBe("echo ünö 日本\n\tx");
});

test("a terminal whose file is gone says so, and the page stays", async ({
  page,
}) => {
  await launch(page, {
    events: events([
      shown(block("t", 1, { kind: "terminal", state: "running", until: 0 })),
    ]),
  });
  // A newer version was published while this page was open, so its own file is gone.
  await page.route("**/assets/terminal-*.js", (r) => r.fulfill({ status: 404 }));
  await page.getByRole("button", { name: "Show", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText(
    "Close Bloop and open it again",
  );
  await page.getByRole("button", { name: "Back" }).last().click();
  await expect(page.getByRole("log")).toBeVisible();
});
