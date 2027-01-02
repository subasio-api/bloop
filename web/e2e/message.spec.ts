// Bloop Message as someone uses it. The window runs for real in the browser;
// behind it is a stand-in for the core that keeps messages, delivers them when
// the other device is there, and pushes changes the way the core does. What
// the core itself does with messages is tested in crates/transfer-core.
import { expect, test, type Locator, type Page } from "@playwright/test";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const KEY = "ab".repeat(32);
const DAY = 24 * 60 * 60 * 1000;
const PIXEL =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

type Core = {
  /** Everything asked of the core, snapshots left out. */
  asked: { op: string; value: any; paths: string[] }[];
  listens: string[];
  there: boolean;
  snap: any;
  messages: any[];
  picks: string[];
  refuse: string;
  push: () => void;
  arrive: (m: object) => void;
  reach: (there: boolean) => void;
  tell: (event: string, payload: unknown) => void;
};
const core = <T = void, A = undefined>(
  page: Page,
  run: (c: Core, a: A) => T,
  arg?: A,
) =>
  page.evaluate(
    `(${run.toString()})(window.__core, ${JSON.stringify(arg)})`,
  ) as Promise<T>;
const asked = (page: Page, op: string) =>
  core(page, (c, op) => c.asked.filter((a) => a.op === op), op);

async function launch(
  page: Page,
  { on = true, there = true, light = true, typing = false } = {},
) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.addInitScript(
    ({ KEY, DAY, on, there, light, typing }) => {
      const w = window as any;
      const perms = {
        auto_accept: false,
        away_hold: false,
        message: true,
        interact: false,
        clipboard: false,
      };
      const person: any = {
        id: "p1",
        name: "Maya",
        color: "",
        notes: "",
        root: null,
        root_claim: null,
        tier: "trusted",
        perms,
        effective: { ...perms },
        offered: { ...perms, auto_accept: true, away_hold: true },
        muted: false,
        hold_paused: false,
        hold_quota: 2 ** 31,
        hold_expiry_ms: 7 * DAY,
        devices: [
          {
            key: KEY,
            name: "Maya’s Mac",
            kind: "computer",
            caps: ["0.7.0"],
            reach: "online",
            last_seen: 0,
            replaces: null,
          },
        ],
        last_seen: 0,
      };
      if (typing) person.typing = true;
      const overview = () => ({
        changes: 1,
        unread: {} as Record<string, number>,
        typing: [] as string[],
        holds: false,
      });
      const snap: any = {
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
        peers: [
          { id: KEY, name: "Maya’s Mac" },
          { id: "cd".repeat(32), name: "Someone nearby" },
        ],
        args: [],
        jobs: [],
        history: [],
        held: [],
        pairing: null,
        preparing: null,
        modules: ["message"],
        people: { alerts: [], hold_total: 10 * 2 ** 30, people: [person] },
        prefs: {
          light,
          offline: false,
          trusted: [KEY],
          login: false,
          saved: { [KEY]: "Maya’s Mac" },
          modules: { message: on },
        },
      };
      if (on) snap.messages = overview();
      const heard: Record<string, ((e: unknown) => void)[]> = {};
      const callbacks: ((e: unknown) => void)[] = [];
      const id = (n: number) => n.toString(16).padStart(32, "0");
      const c: any = {
        asked: [],
        snapshots: 0,
        listens: [],
        there,
        snap,
        messages: [],
        picks: [],
        refuse: "",
        push() {
          if (snap.messages) snap.messages.changes++;
          for (const run of heard.messages ?? [])
            run({ event: "messages", id: 1, payload: null });
        },
        tell(event: string, payload: unknown) {
          for (const run of heard[event] ?? []) run({ event, id: 1, payload });
        },
        add(m: any) {
          const seq = c.messages.length + 1;
          c.messages.push({
            seq,
            id: id(seq),
            chat: "p1",
            mine: false,
            author: KEY,
            known: true,
            text: "",
            at: Date.now(),
            quote: null,
            to: [],
            files: null,
            edited: false,
            gone: false,
            reactions: [],
            follows: [],
            ...m,
          });
          return id(seq);
        },
        arrive(m: any) {
          c.add(m);
          snap.messages.unread = { p1: (snap.messages.unread.p1 ?? 0) + 1 };
          c.push();
        },
        reach(now: boolean) {
          c.there = now;
          if (now)
            for (const m of c.messages)
              for (const d of m.to)
                if (d.state === "waiting") d.state = "delivered";
          c.push();
        },
      };
      w.__core = c;
      const answer: Record<string, (v: any, paths: string[]) => unknown> = {
        snapshot: () => (c.snapshots++, snap),
        pick: () => c.picks,
        module: ({ name, on }) => {
          snap.prefs.modules = { [name]: on };
          if (on) snap.messages = overview();
          else delete snap.messages;
        },
        people: (v) => {
          if (v.do === "permission") {
            person.perms[v.perm] = person.effective[v.perm] = v.on;
          } else if (v.on) person[v.do] = true;
          else delete person[v.do];
        },
        "message-latest": () => {
          const last = new Map<string, any>();
          for (const m of c.messages) last.set(m.chat, m);
          return [...last].map(([person, m]) => ({ ...m, person }));
        },
        group: (v) => {
          if (c.refuse) throw c.refuse;
          const all = (snap.messages.groups ??= []);
          const g = all.find((g: any) => g.key === v.group);
          if (v.do === "make") {
            all.push({
              key: "g:1",
              name: v.name || "Maya",
              turn: 1,
              mine: true,
              here: true,
              muted: false,
              unread: 0,
              typing: [],
              there: [],
              people: [
                {
                  name: "Test Mac",
                  devices: ["me"],
                  me: true,
                  maker: true,
                  left: false,
                },
                {
                  name: "Maya",
                  devices: [KEY],
                  me: false,
                  maker: false,
                  left: false,
                },
              ],
            });
            return "g:1";
          }
          if (v.do === "change" && v.name) g.name = v.name;
          if (v.do === "change" && v.without)
            g.people = g.people.filter(
              (p: any) => !p.devices.some((d: string) => v.without.includes(d)),
            );
          if (v.do === "mute") g.muted = v.on;
          if (v.do === "leave") g.here = false;
          if (v.do === "forget") snap.messages.groups = [];
          if (v.do !== "look") c.push();
        },
        "message-alter": ({ seq, change }) => {
          if (c.refuse) throw c.refuse;
          const m = c.messages.find((m: any) => m.seq === seq);
          if (change.do === "edit")
            Object.assign(m, { text: change.text, edited: true });
          else if (change.do === "delete")
            Object.assign(m, { gone: true, text: "", reactions: [] });
          else {
            const all = m.reactions.filter(
              (r: any) => r.emoji !== change.emoji,
            );
            if (change.on) all.push({ emoji: change.emoji, by: [""] });
            m.reactions = all;
          }
          c.push();
        },
        messages: ({ find, limit, around, person }) => {
          const here = c.messages.filter(
            (m: any) => !person || m.chat === person,
          );
          if (find)
            return {
              messages: here
                .filter((m: any) =>
                  m.text.toLowerCase().includes(find.toLowerCase()),
                )
                .map((m: any) => ({ ...m, person: m.chat }))
                .reverse(),
              more: false,
            };
          const end = around ? around + 5 : here.length;
          const from = Math.max(0, end - limit);
          return { messages: here.slice(from, end), more: from > 0 };
        },
        "message-send": ({ text, re, person }, paths) => {
          if (c.refuse) throw c.refuse;
          const quoted = c.messages.find((m: any) => m.id === re);
          const n = c.messages.length + 1;
          const files = paths.length
            ? {
                transfer: `t${n}`,
                to: KEY,
                here: false,
                name: paths[0].split("/").pop(),
                count: paths.length,
                total: 2_000_000,
                preview: null,
              }
            : null;
          c.add({
            chat: person,
            mine: true,
            author: "me",
            text,
            quote: quoted ? { mine: quoted.mine, text: quoted.text } : null,
            files,
            to: [
              {
                device: KEY,
                state: c.there ? "delivered" : "waiting",
                why: "away",
                expires: Date.now() + 30 * DAY,
              },
            ],
          });
          c.push();
          return id(n);
        },
        sound: (v) => {
          if (v.do === "look")
            return {
              mics: [{ id: "m1", name: "Studio Mic" }],
              speakers: [{ id: "s1", name: "Headphones" }],
            };
          if (v.do === "level") return { level: 0.1, mic: true };
          if (v.do === "choose") {
            if (v.key === "F9") throw "Another program uses that key.";
            const { do: _, ...chosen } = v;
            snap.prefs.sound = chosen;
          }
        },
        "message-read": () => {
          snap.messages.unread = {};
          c.push();
        },
      };
      w.isTauri = true;
      w.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: (run: (e: unknown) => void) => callbacks.push(run),
        invoke: async (cmd: string, a: any = {}) => {
          if (cmd === "plugin:event|listen") {
            c.listens.push(a.event);
            (heard[a.event] ??= []).push(callbacks[a.handler - 1]);
          }
          if (cmd !== "command") return 1;
          let value = a.value;
          try {
            value = JSON.parse(value);
          } catch {}
          if (a.op !== "snapshot")
            c.asked.push({ op: a.op, value, paths: a.paths });
          const out = answer[a.op]?.(value, a.paths);
          return out === undefined ? null : structuredClone(out);
        },
      };
      w.__heard = heard;
    },
    { KEY, DAY, on, there, light, typing },
  );
  await page.goto(DESKTOP);
  await expect(page.locator(".peers")).toContainText("Maya");
  return errors;
}

const button = (page: Page) =>
  page.locator(".peers").getByRole("button", { name: /^Messages with Maya/ });
/** What can be done with a message shows while the pointer is on it. */
const tool = async (page: Page, text: string, name: string) => {
  const it = log(page).locator("li.said", { hasText: text }).last();
  await it.hover();
  await it.getByRole("button", { name, exact: true }).click();
};
const place = (page: Page, name: string | RegExp) =>
  page.getByRole("navigation", { name: "Bloop" }).getByRole("button", { name });
const box = (page: Page) =>
  page.getByRole("textbox", { name: "Message to Maya" });
const log = (page: Page) => page.getByRole("log");
async function talk(page: Page) {
  await button(page).click();
  await expect(box(page)).toBeFocused();
}
async function say(page: Page, text: string) {
  await box(page).fill(text);
  await box(page).press("Enter");
  await expect(log(page)).toContainText(text);
}

test("off, nothing of messages is shown, asked or listened for; on, one button appears", async ({
  page,
}) => {
  const errors = await launch(page, { on: false });
  await expect(button(page)).toHaveCount(0);
  await page.getByRole("button", { name: "Settings" }).click();
  const choice = page.getByRole("checkbox", { name: "Messages" });
  await expect(choice).not.toBeChecked();
  await expect(page.getByText(/Interact|Reach\b/)).toHaveCount(0);
  await expect(page.getByText("Deliver messages for")).toHaveCount(0);
  expect(await core(page, (c) => c.listens)).not.toContain("messages");
  expect(
    await core(page, (c) => c.asked.map((a) => a.op).join()),
  ).not.toContain("message");

  await choice.check();
  expect((await asked(page, "module"))[0].value).toEqual({
    name: "message",
    on: true,
  });
  await page.getByRole("button", { name: "Close" }).click();
  // Beside the trusted friend only, never beside a device that is just nearby.
  await expect(button(page)).toHaveCount(1);
  await expect(page.locator(".peer-line")).toHaveCount(1);

  // Off again takes an open thread and everything else away with it.
  await talk(page);
  await core(page, (c) => {
    delete c.snap.messages;
    c.push();
  });
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(button(page)).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("text goes out, comes in, is counted, and is answered", async ({
  page,
}) => {
  const errors = await launch(page);
  await core(page, (c) => c.arrive({ text: "Lunch tomorrow?" }));
  await expect(button(page)).toHaveAccessibleName("Messages with Maya, 1 new");
  await talk(page);
  await expect(log(page)).toContainText("Lunch tomorrow?");
  // Seen, so no longer new.
  await expect.poll(() => asked(page, "message-read")).toHaveLength(1);

  await tool(page, "Lunch tomorrow?", "Reply to: Lunch tomorrow?");
  await expect(box(page)).toBeFocused();
  await box(page).fill("Yes");
  // Shift and Enter makes a new line instead of sending.
  await box(page).press("Shift+Enter");
  await box(page).pressSequentially("at one");
  expect(await asked(page, "message-send")).toHaveLength(0);
  await box(page).press("Enter");
  const mine = log(page).locator("li.mine");
  await expect(mine.locator("blockquote")).toContainText("Lunch tomorrow?");
  await expect(mine).toContainText("Delivered");
  await expect(box(page)).toHaveValue("");
  const [sent] = await asked(page, "message-send");
  expect(sent.value.text).toBe("Yes\nat one");
  expect(sent.value.re).toBe("1".padStart(32, "0"));

  // One that comes in while the thread is open is shown without a poll.
  await core(page, (c) => c.arrive({ text: "See you there" }));
  await expect(log(page)).toContainText("See you there", { timeout: 1000 });
  // Words are shown as words.
  await core(page, (c) => c.arrive({ text: "<img src=x onerror=boom()>" }));
  await expect(log(page)).toContainText("<img src=x onerror=boom()>");
  expect(errors).toEqual([]);
});

test("away, a message says it waits and for how long, then is delivered", async ({
  page,
}) => {
  await launch(page, { there: false });
  await talk(page);
  await say(page, "When you are back");
  const mine = log(page).locator("li.mine");
  await expect(mine).toContainText("Waiting for Maya · Expires in 30 days");
  await expect(mine).not.toContainText(/Sent|Delivered/);
  await core(page, (c) => c.reach(true));
  await expect(mine).toContainText("Delivered");
  await expect(mine).not.toContainText("Waiting");
});

test("what could not be sent stays written, with a plain reason", async ({
  page,
}) => {
  await launch(page);
  await talk(page);
  await core(page, (c) => (c.refuse = "Too many messages are waiting."));
  await box(page).fill("Keep me");
  await box(page).press("Enter");
  await expect(page.getByRole("alert")).toContainText("Too many messages");
  await expect(box(page)).toHaveValue("Keep me");
  // Leaving does not lose it either.
  await place(page, "Send").click();
  await expect(log(page)).toHaveCount(0);
  await talk(page);
  await expect(box(page)).toHaveValue("Keep me");
  await box(page).fill("x".repeat(4001));
  await expect(
    page.locator("form").getByRole("button", { name: "Send" }),
  ).toBeDisabled();
  await expect(page.getByText("Keep it under 4,000 characters.")).toBeVisible();
});

test("a message that was never delivered can be sent again", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => {
    (c as any).add({
      mine: true,
      text: "Long ago",
      to: [{ device: "x", state: "expired", why: "away", expires: 1 }],
    });
    c.push();
  });
  await talk(page);
  await expect(log(page)).toContainText("Not delivered.");
  await page.getByRole("button", { name: "Send again" }).click();
  await expect(log(page).locator("li.mine")).toHaveCount(2);
  expect((await asked(page, "message-send"))[0].value.text).toBe("Long ago");
});

const job = (over: object) => ({
  id: "j1",
  file: "film.mov",
  peer: KEY,
  count: 1,
  total: 2_000_000,
  done: 500_000,
  speed: 1,
  route: "LAN",
  rtt: 1,
  state: "Transferring",
  error: "",
  sending: true,
  stalled: false,
  failed: 0,
  notes: [],
  retry: false,
  programs: 0,
  message: "",
  at: 5,
  ...over,
});
const jobs = (page: Page, all: object[], history: object[] = []) =>
  core(
    page,
    (c, a) => {
      c.snap.jobs = a.all;
      c.snap.history = a.history;
      c.push();
    },
    { all, history },
  );

test("files are attached, and followed until the friend has them", async ({
  page,
}) => {
  const errors = await launch(page);
  await talk(page);
  await core(page, (c) => (c.picks = ["/tmp/film.mov", "/tmp/extra.txt"]));
  await page.getByRole("button", { name: "Attach files" }).click();
  // Taking one back removes it, and does not send the rest.
  await page.getByRole("button", { name: "Remove extra.txt" }).click();
  await expect(page.getByRole("list", { name: "Files to send" })).toHaveText(
    "film.mov",
  );
  expect(await asked(page, "message-send")).toHaveLength(0);
  await box(page).fill("The film");
  await box(page).press("Enter");
  const mine = log(page).locator("li.mine");
  await expect(mine).toContainText("film.mov");
  const [sent] = await asked(page, "message-send");
  expect(sent.paths).toEqual(["/tmp/film.mov"]);

  await jobs(page, [
    job({ transfer: "t1", state: "Awaiting acceptance", done: 0 }),
  ]);
  await expect(mine).toContainText("Waiting for Maya to accept");
  await jobs(page, [job({ transfer: "t1" })]);
  const bar = mine.getByRole("progressbar", { name: "Progress of film.mov" });
  await expect(bar).toHaveAttribute("value", "500000");
  await mine.getByRole("button", { name: "Pause film.mov" }).click();
  await jobs(page, [job({ transfer: "t1", state: "Paused" })]);
  await expect(mine).toContainText("Paused");
  await mine.getByRole("button", { name: "Resume film.mov" }).click();
  await jobs(page, [job({ transfer: "t1", stalled: true })]);
  await expect(mine).toContainText("Waiting for Maya’s device");
  await mine.getByRole("button", { name: "Cancel film.mov" }).click();
  for (const op of ["pause", "resume", "cancel"])
    expect((await asked(page, op)).map((a) => a.value)).toEqual(["j1"]);

  // Failed says so once, in plain words, with the one thing to do.
  const failed = job({
    transfer: "t1",
    state: "Failed",
    error: "peer closed the stream",
    retry: true,
  });
  await jobs(page, [failed], [failed]);
  await expect(mine).toContainText("Maya didn’t get it.");
  await expect(mine).not.toContainText("stream");
  await mine.getByRole("button", { name: "Retry" }).click();
  expect((await asked(page, "retry"))[0].value).toBe("j1");
  await jobs(page, [], [job({ transfer: "t1", state: "Complete" })]);
  await expect(mine).toContainText("Maya has it");
  await expect(bar).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("files that come in show a picture, ask first, and open where they were saved", async ({
  page,
}) => {
  await launch(page);
  await core(
    page,
    (c, png) =>
      c.arrive({
        text: "From the trip",
        files: {
          transfer: "t9",
          to: "me",
          here: true,
          name: "beach.png",
          count: 1,
          total: 2_000_000,
          preview: { type: "image/png", data: png },
        },
      }),
    PIXEL,
  );
  const coming = {
    id: "j9",
    transfer: "t9",
    sending: false,
    file: "beach.png",
  };
  await jobs(page, [
    job({ ...coming, state: "Request", files: [["beach.png", 2_000_000]] }),
  ]);
  await talk(page);
  await expect(log(page).locator(".picture img")).toHaveAttribute(
    "src",
    /^data:image\/png/,
  );
  await log(page).getByRole("button", { name: "Accept" }).click();
  expect((await asked(page, "accept"))[0].value).toBe("j9");
  await jobs(page, [job(coming)]);
  await expect(log(page)).toContainText("Receiving");
  await jobs(
    page,
    [],
    [job({ ...coming, state: "Complete", path: "/tmp/beach.png", at: 77 })],
  );
  await expect(log(page)).toContainText("Saved");
  await log(page).getByRole("button", { name: "Show in folder" }).click();
  expect((await asked(page, "reveal"))[0].value).toBe(77);
});

test("files dropped on an open thread are attached to it", async ({ page }) => {
  await launch(page);
  await talk(page);
  await page.evaluate(() => {
    for (const run of (window as any).__heard["tauri://drag-drop"])
      run({
        event: "tauri://drag-drop",
        id: 1,
        payload: { paths: ["/tmp/dropped.pdf"], position: { x: 5, y: 5 } },
      });
  });
  await expect(page.getByRole("list", { name: "Files to send" })).toHaveText(
    "dropped.pdf",
  );
  // Not under Send as well.
  await place(page, "Send").click();
  await expect(page.locator("main")).not.toContainText("dropped.pdf");
});

test("search finds a message and shows it where it was said", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => {
    for (let i = 1; i <= 120; i++)
      (c as any).add({ text: i === 12 ? "The blue bicycle" : `Line ${i}` });
    c.push();
  });
  await talk(page);
  await expect(
    log(page).getByText("Line 120", { exact: true }),
  ).toBeInViewport();
  const search = page.getByRole("searchbox");
  await search.fill("bicycle");
  await expect(page.getByRole("status").first()).toHaveText("1 message");
  // Escape leaves the search, not the messages.
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(log(page)).toBeVisible();
  await search.fill("nothing like it");
  await expect(page.getByText("Nothing found.")).toBeVisible();
  await search.fill("BLUE");
  await page.getByRole("button", { name: /The blue bicycle/ }).click();
  await expect(log(page).getByText("The blue bicycle")).toBeInViewport();
  await page.getByRole("button", { name: "Show newest" }).click();
  await expect(
    log(page).getByText("Line 120", { exact: true }),
  ).toBeInViewport();
});

test("what is being read stays in place when others come or go around it", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => {
    for (let i = 1; i <= 120; i++) (c as any).add({ text: `Line ${i}` });
    c.push();
  });
  await talk(page);
  await expect(
    log(page).getByText("Line 120", { exact: true }),
  ).toBeInViewport();
  // Earlier ones come by themselves before the top is reached.
  const line = log(page).getByText("Line 75", { exact: true });
  await expect(log(page).getByText("Line 21", { exact: true })).toHaveCount(0);
  await line.evaluate((e) => e.scrollIntoView({ block: "center" }));
  await expect(line).toBeInViewport();
  const before = (await line.boundingBox())!.y;
  await expect(log(page).getByText("Line 21", { exact: true })).toBeAttached();
  expect(Math.abs((await line.boundingBox())!.y - before)).toBeLessThan(3);
  // One that arrives below neither moves it nor counts as seen.
  await core(page, (c) => c.arrive({ text: "New below" }));
  await expect(log(page)).toContainText("New below");
  expect(Math.abs((await line.boundingBox())!.y - before)).toBeLessThan(3);
  expect(await asked(page, "message-read")).toHaveLength(0);
});

test("writing and reading are told only to someone chosen, and both start off", async ({
  page,
}) => {
  await launch(page);
  await talk(page);
  await box(page).pressSequentially("Hello");
  expect(await asked(page, "message-typing")).toHaveLength(0);

  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("button", { name: "Manage devices" }).click();
  await page.getByText("Trusted friend").first().waitFor({ state: "attached" });
  await page.getByText("Trust and devices").click();
  const writing = page.getByRole("checkbox", {
    name: "Let Maya see when I’m writing",
  });
  const read = page.getByRole("checkbox", {
    name: "Let Maya see when I’ve read messages",
  });
  await expect(writing).not.toBeChecked();
  await expect(read).not.toBeChecked();
  await writing.click();
  await expect(writing).toBeChecked();
  await expect(read).not.toBeChecked();
  await read.click();
  await expect(read).toBeChecked();
  expect((await asked(page, "people")).map((a) => a.value)).toEqual([
    { do: "typing", person: "p1", on: true },
    { do: "receipts", person: "p1", on: true },
  ]);
  await page.getByRole("button", { name: "Close" }).click();

  await box(page).pressSequentially(" there, how are you");
  // Said once, not with every key.
  expect(await asked(page, "message-typing")).toHaveLength(1);
  await core(page, (c) => {
    c.snap.messages.typing = ["p1"];
    c.push();
  });
  await expect(page.getByText("Maya is writing…")).toBeVisible();
});

test("messages turned off for a friend leave them readable, with the way back", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => c.arrive({ text: "Still here" }));
  await talk(page);
  await core(page, (c) => {
    c.snap.people.people[0].effective.message = false;
    c.push();
  });
  await expect(page.getByText("Messages are off for Maya.")).toBeVisible();
  await expect(log(page)).toContainText("Still here");
  await expect(box(page)).toHaveCount(0);
  await expect(
    page.getByRole("button", { name: "Manage devices" }),
  ).toBeVisible();
  await place(page, "Send").click();
  await expect(button(page)).toHaveCount(0);
});

test("the keyboard alone opens, writes, answers and closes", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => c.arrive({ text: "Hi" }));
  await button(page).focus();
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  await page.keyboard.type("Hello");
  await page.keyboard.press("Enter");
  await expect(log(page)).toContainText("Hello");
  await expect(box(page)).toBeFocused();
  // Back past the button for files and what can be done with each message.
  const reached: string[] = [];
  const now = () =>
    page.evaluate(
      () => document.activeElement?.getAttribute("aria-label") ?? "",
    );
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press("Shift+Tab");
    reached.push(await now());
  }
  expect(reached).toEqual([
    "Attach files",
    "Reply to: Hello",
    "Reply to: Hi",
    "Messages with Maya",
  ]);
  // One stop for each message; the arrows go through its other choices.
  await page.keyboard.press("Tab");
  await page.keyboard.press("ArrowLeft");
  expect(await now()).toBe("Add a reaction");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("Enter");
  await expect(log(page).getByLabel("😂 from You")).toBeVisible();
});

/** The lowest contrast of any words shown, by the WCAG formula. */
const contrast = (at: Locator) =>
  at.evaluate((root) => {
    const pen = document.createElement("canvas").getContext("2d", {
      willReadFrequently: true,
    })!;
    const over = (colors: string[]) => {
      pen.clearRect(0, 0, 1, 1);
      for (const c of colors) {
        pen.fillStyle = c;
        pen.fillRect(0, 0, 1, 1);
      }
      return [...pen.getImageData(0, 0, 1, 1).data].slice(0, 3);
    };
    const light = (rgb: number[]) => {
      const [r, g, b] = rgb.map((v) => {
        v /= 255;
        return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    };
    let worst = { ratio: 21, words: "" };
    for (const e of [root, ...root.querySelectorAll("*")]) {
      const words = [...e.childNodes]
        .filter((n) => n.nodeType === Node.TEXT_NODE)
        .map((n) => n.textContent!.trim())
        .join("");
      const field = e as HTMLTextAreaElement;
      if (!words && !field.value) continue;
      if (e.closest(":disabled")) continue;
      const behind: string[] = [];
      for (let p: Element | null = e; p; p = p.parentElement)
        behind.unshift(getComputedStyle(p).backgroundColor);
      const a = light(over(behind));
      const b = light(over([...behind, getComputedStyle(e).color]));
      const ratio = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
      if (ratio < worst.ratio) worst = { ratio, words: words || "field" };
    }
    return worst;
  });

for (const light of [true, false])
  test(`${light ? "light" : "dark"}: words are readable, targets are large, and the smallest window fits`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 660, height: 600 });
    await launch(page, { light, there: false });
    await core(
      page,
      (c, png) => {
        const add = (c as any).add;
        add({ text: "W".repeat(300) });
        add({
          text: "Look",
          files: {
            transfer: "t2",
            to: "me",
            here: true,
            name: "a-very-long-name-".repeat(8) + ".png",
            count: 3,
            total: 5e6,
            preview: { type: "image/png", data: png },
          },
        });
        add({
          mine: true,
          text: "Never came",
          quote: { mine: false, text: "Look" },
          to: [{ device: "x", state: "expired", why: "away", expires: 1 }],
        });
        c.push();
      },
      PIXEL,
    );
    await jobs(page, [
      job({
        id: "j2",
        transfer: "t2",
        sending: false,
        state: "Request",
        count: 3,
        programs: 1,
        files: [
          ["a.png", 1],
          ["b.png", 1],
          ["c.exe", 1],
        ],
      }),
    ]);
    await talk(page);
    await core(page, (c) => (c.picks = ["/tmp/one.txt"]));
    await page.getByRole("button", { name: "Attach files" }).click();
    await log(page).locator("li.said").nth(1).hover();
    await page.getByRole("button", { name: "Reply to: Look" }).click();
    await box(page).fill("Fine");
    await expect(page.getByText("Reply to Maya: Look")).toBeVisible();

    const all = page.locator(".chat");
    const worst = await contrast(all);
    expect(worst.ratio, worst.words).toBeGreaterThanOrEqual(4.5);
    const small = await all
      .locator("button, input[type=search], textarea")
      .evaluateAll((all) =>
        all
          .map((e) => ({ r: e.getBoundingClientRect(), e }))
          .filter(({ r }) => r.width < 40 || r.height < 40)
          .map(({ e }) => e.getAttribute("aria-label") ?? e.textContent),
      );
    expect(small).toEqual([]);
    const wide = await page.evaluate(() =>
      [
        document.documentElement,
        ...document.querySelectorAll(".chat, .conversation, .talks, .log"),
      ]
        .filter((e) => e.scrollWidth > e.clientWidth + 1)
        .map((e) => e.className || e.localName),
    );
    expect(wide).toEqual([]);
    await page.screenshot({
      path: `target/shots/message-${light ? "light" : "dark"}.png`,
    });
  });

test("a voice note from a phone plays, grows while it is spoken, and is answered", async ({
  page,
}) => {
  const errors = await launch(page);
  // A real sound: the browser records a tone, as the phone app would.
  const sound = await page.evaluate(async () => {
    const c = new AudioContext();
    const [o, d] = [c.createOscillator(), c.createMediaStreamDestination()];
    o.connect(d);
    o.start();
    const r = new MediaRecorder(d.stream, {
      mimeType: "audio/webm;codecs=opus",
    });
    const parts: Blob[] = [];
    r.ondataavailable = (e) => parts.push(e.data);
    r.start();
    await new Promise((ok) => setTimeout(ok, 1200));
    await new Promise((ok) => ((r.onstop = ok), r.stop()));
    const bytes = new Uint8Array(await new Blob(parts).arrayBuffer());
    return btoa(String.fromCharCode(...bytes));
  });
  await page.evaluate((data) => {
    const inner = (window as any).__TAURI_INTERNALS__;
    const before = inner.invoke;
    inner.invoke = async (cmd: string, a: any = {}) => {
      const out = await before(cmd, a);
      return a.op === "message-voice" ? { type: "audio/webm", data } : out;
    };
  }, sound);
  await core(page, (c) =>
    c.arrive({ voice: { ms: 1000, parts: 1, whole: false } }),
  );
  await talk(page);
  await expect(log(page)).toContainText("Still speaking or on its way");
  await core(page, (c) => {
    c.messages[0].voice = { ms: 1200, parts: 2, whole: true };
    c.push();
  });
  await expect(log(page)).not.toContainText("Still speaking");
  await page.getByRole("button", { name: "Play voice note, 0:01" }).click();
  await expect(
    page.getByRole("button", { name: "Pause voice note" }),
  ).toBeVisible();
  await expect(
    page.getByRole("button", { name: /^Play voice note/ }),
  ).toBeVisible({ timeout: 10_000 });
  await expect(log(page).getByRole("alert")).toHaveCount(0);
  expect((await asked(page, "message-voice"))[0].value).toMatchObject({
    person: "p1",
    author: KEY,
  });
  await log(page).locator("li.said").first().hover();
  await page.getByRole("button", { name: "Reply to: Voice note" }).click();
  await expect(page.getByText("Reply to Maya: Voice note")).toBeVisible();
  expect(errors).toEqual([]);
});

test("letting phones know is offered only with messages on, and starts off", async ({
  page,
}) => {
  await launch(page, { on: false });
  await page.getByRole("button", { name: "Settings" }).click();
  const choice = page.getByRole("checkbox", { name: /^Let phones know/ });
  await expect(choice).toHaveCount(0);
  await page.getByRole("checkbox", { name: "Messages" }).check();
  await expect(choice).not.toBeChecked();
  await choice.click();
  expect((await asked(page, "message-ring"))[0].value).toBe("on");
});

test("a message is reacted to, edited and deleted, and says how that stands", async ({
  page,
}) => {
  const errors = await launch(page);
  await core(page, (c) => c.arrive({ text: "Dinner at eight?" }));
  await talk(page);
  await tool(page, "Dinner", "React with 👍");
  const mine = log(page).getByLabel("👍 from You");
  await expect(mine).toHaveAttribute("aria-pressed", "true");
  // The other side put the same one on it: counted together.
  await core(page, (c) => {
    c.messages[0].reactions = [{ emoji: "👍", by: ["", "ab".repeat(32)] }];
    c.push();
  });
  await expect(log(page).getByLabel("👍 from You and Maya")).toHaveText("👍 2");
  await log(page).getByLabel("👍 from You and Maya").click();
  await expect(log(page).locator(".signs")).toHaveCount(0);
  // Any other, found by its name.
  await tool(page, "Dinner", "Add a reaction");
  await page.getByRole("searchbox", { name: "Find an emoji" }).fill("rock");
  await page.keyboard.press("Enter");
  await expect(log(page).getByLabel("🚀 from You")).toBeVisible();
  expect(
    (await asked(page, "message-alter")).map((a) => a.value.change),
  ).toEqual([
    { do: "react", emoji: "👍", on: true },
    { do: "react", emoji: "👍", on: false },
    { do: "react", emoji: "🚀", on: true },
  ]);
  // What somebody else wrote is theirs to change.
  const theirs = log(page).locator("li.said").first();
  await expect(theirs.getByRole("button", { name: "Edit" })).toHaveCount(0);
  await expect(theirs.getByRole("button", { name: "Delete" })).toHaveCount(0);

  await say(page, "Yes, eigth");
  await box(page).press("ArrowUp");
  const field = page.getByRole("textbox", { name: "Edit message" });
  await expect(field).toBeFocused();
  await field.press("Escape");
  await expect(field).toHaveCount(0);
  await expect(box(page)).toBeFocused();
  await tool(page, "eigth", "Edit");
  await field.fill("Yes, eight");
  await field.press("Enter");
  await expect(log(page)).toContainText("Yes, eight");
  await expect(log(page)).toContainText("Edited");
  await expect(field).toHaveCount(0);

  // One that did not work says so and changes nothing.
  await core(page, (c) => (c.refuse = "Too many messages are waiting."));
  await tool(page, "Yes, eight", "Delete");
  await page.getByRole("button", { name: "Delete message" }).click();
  await expect(log(page).getByRole("alert")).toContainText("Too many");
  await core(page, (c) => (c.refuse = ""));
  await tool(page, "Yes, eight", "Delete");
  await page.getByRole("button", { name: "Keep it" }).click();
  await tool(page, "Yes, eight", "Delete");
  await page.getByRole("button", { name: "Delete message" }).click();
  await expect(log(page)).toContainText("Message deleted");
  await expect(log(page)).not.toContainText("Yes");
  // An older Bloop cannot delete it, and that is not kept quiet.
  await core(page, (c) => {
    c.messages[1].follows = [
      { device: "x", state: "unable", why: "away", expires: 1 },
    ];
    c.push();
  });
  await expect(log(page)).toContainText("older Bloop and can still see it");
  expect(errors).toEqual([]);
});

test("a message is there the moment it is sent, before the core has it", async ({
  page,
}) => {
  await launch(page);
  await page.evaluate(() => {
    const inner = (window as any).__TAURI_INTERNALS__;
    const before = inner.invoke;
    inner.invoke = async (cmd: string, a: any = {}) => {
      if (a.op === "message-send")
        await new Promise((ok) => ((window as any).__let = ok));
      return before(cmd, a);
    };
  });
  await talk(page);
  await box(page).fill("One");
  await box(page).press("Enter");
  await expect(log(page).getByText("One")).toBeVisible();
  await expect(box(page)).toHaveValue("");
  // Nobody has it yet, so nothing says so.
  await expect(log(page)).not.toContainText(/Sent|Delivered/);
  await box(page).fill("Two");
  await box(page).press("Enter");
  await expect(log(page).getByText("Two")).toBeVisible();
  // In the order they were written, and each once.
  expect(await asked(page, "message-send")).toHaveLength(0);
  await page.evaluate("window.__let()");
  await expect.poll(() => asked(page, "message-send")).toHaveLength(1);
  await page.waitForTimeout(50);
  await page.evaluate("window.__let()");
  await expect(log(page)).toContainText("Delivered");
  await expect(log(page).locator("li.mine")).toHaveCount(2);
  await expect(log(page).locator("li.mine").first()).toContainText("One");
});

test("where the new ones begin is marked when somebody comes back", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) => {
    (c as any).add({ text: "Old" });
    c.arrive({ text: "Fresh one" });
    c.arrive({ text: "Fresh two" });
  });
  await talk(page);
  const line = log(page).locator("li.fresh");
  await expect(line).toHaveCount(1);
  await expect(line.locator("+ li")).toContainText("Fresh one");
  // One name for what one person wrote in a row.
  await expect(log(page).locator("li.said.first")).toHaveCount(2);
  await say(page, "Here");
  await expect(line).toHaveCount(0);
});

test("anything is found from anywhere with one key", async ({ page }) => {
  const errors = await launch(page);
  await core(page, (c) => {
    for (let i = 1; i <= 90; i++)
      (c as any).add({ text: i === 5 ? "The blue bicycle" : `Line ${i}` });
    c.push();
  });
  await page.keyboard.press("ControlOrMeta+k");
  const field = page.getByRole("combobox");
  await expect(field).toBeFocused();
  await field.fill("may");
  await page.keyboard.press("Enter");
  await expect(box(page)).toBeFocused();
  await place(page, "Send").click();
  await page.keyboard.press("ControlOrMeta+k");
  await field.fill("bicycle");
  await expect(page.getByRole("option")).toHaveCount(1);
  await page.keyboard.press("Enter");
  await expect(log(page).getByText("The blue bicycle")).toBeInViewport();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+k");
  await field.fill("sen");
  await page.keyboard.press("Enter");
  await expect(page.locator(".peers")).toBeVisible();
  expect(errors).toEqual([]);
});

test("a link opens in the browser, and only a real one is a link", async ({
  page,
}) => {
  await launch(page);
  await core(page, (c) =>
    c.arrive({
      text: "See https://example.com/a. Not https://bank.example@evil.example",
    }),
  );
  await talk(page);
  await expect(log(page).getByRole("link")).toHaveCount(1);
  await log(page).getByRole("link").click();
  expect((await asked(page, "open-link"))[0].value).toBe(
    "https://example.com/a",
  );
});

/** A group that Lee made, whom this person does not know. */
const LEE = "ef".repeat(32);
const trip = (page: Page, more: object = {}) =>
  core(
    page,
    (c, [KEY, LEE, more]: any) => {
      c.snap.messages.groups = [
        {
          key: "g:1",
          name: "Trip",
          turn: 2,
          mine: false,
          here: true,
          muted: false,
          unread: 0,
          typing: [],
          there: [LEE],
          people: [
            {
              name: "Lee",
              devices: [LEE],
              me: false,
              maker: true,
              left: false,
            },
            {
              name: "Sam",
              devices: ["me"],
              me: true,
              maker: false,
              left: false,
            },
            {
              name: "May M.",
              devices: [KEY],
              me: false,
              maker: false,
              left: false,
            },
          ],
          ...more,
        },
      ];
      c.push();
    },
    [KEY, LEE, more],
  );
const inTrip = (page: Page, m: object) =>
  core(page, (c, m) => ((c as any).add({ chat: "g:1", ...m }), c.push()), m);
const group = (page: Page) => page.getByRole("button", { name: /^Group Trip/ });

test("a group is made, named, muted and left", async ({ page }) => {
  const errors = await launch(page);
  await talk(page);
  await page.getByRole("button", { name: "New group" }).click();
  const dialog = page.getByRole("dialog", { name: "New group" });
  const make = dialog.getByRole("button", { name: "Make group" });
  await expect(dialog.getByRole("textbox", { name: "Name" })).toBeFocused();
  await expect(make).toBeDisabled();
  await dialog.getByRole("checkbox", { name: "Maya" }).check();
  await dialog.getByRole("textbox", { name: "Name" }).fill("Trip");
  await make.click();
  await expect(dialog).toHaveCount(0);
  expect((await asked(page, "group"))[0].value).toEqual({
    do: "make",
    name: "Trip",
    people: ["p1"],
  });
  await expect(
    page.getByRole("heading", { name: "Trip" }).first(),
  ).toBeVisible();
  const side = page.getByRole("complementary", { name: "People in Trip" });
  await expect(side.getByRole("listitem")).toHaveCount(2);
  await side.getByRole("button", { name: "Rename" }).click();
  await side.getByRole("textbox").fill("Trip 2");
  await side.getByRole("button", { name: "Save name" }).click();
  await expect(
    page.getByRole("button", { name: "Group Trip 2" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Mute Trip 2" }).click();
  await expect(
    page.getByRole("button", { name: "Unmute Trip 2" }),
  ).toBeVisible();
  // Nobody is taken out, and nothing left, with one press.
  await side.getByRole("button", { name: "Remove Maya" }).click();
  await expect(side).toContainText("keeps what they already have");
  await side.getByRole("button", { name: "Keep" }).click();
  await side.getByRole("button", { name: "Leave", exact: true }).click();
  await side.getByRole("button", { name: "Leave group" }).click();
  await expect(
    page.getByText("You are no longer in this group.").first(),
  ).toBeVisible();
  await expect(page.getByRole("textbox", { name: /^Message to/ })).toHaveCount(
    0,
  );
  await side.getByRole("button", { name: "Delete this chat here" }).click();
  await expect(page.getByRole("button", { name: /^Group/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("in a group it is clear who wrote, who came and who has it", async ({
  page,
}) => {
  await launch(page);
  await talk(page);
  await trip(page);
  await inTrip(page, {
    author: LEE,
    text: "added you to this group",
    news: true,
  });
  await inTrip(page, { author: LEE, text: "Hi both" });
  await inTrip(page, { author: KEY, text: "Hi @Sam", reactions: [] });
  await expect(group(page)).toContainText("Maya: Hi @Sam");
  await group(page).click();
  await expect(log(page).locator("li.news")).toContainText(
    "Lee added you to this group",
  );
  const said = log(page).locator("li.said");
  await expect(said.nth(0)).toContainText("Lee");
  // Somebody saved goes by the name they have here.
  await expect(said.nth(1).locator("strong").first()).toHaveText("Maya");
  await expect(said.nth(1)).toHaveClass(/called/);
  await expect(said.nth(1).locator(".call-name")).toHaveText("@Sam");
  await expect(log(page)).not.toContainText("May M.");
  // Lee only made the group; nobody else can change it.
  const side = page.getByRole("complementary", { name: "People in Trip" });
  await expect(
    side.getByRole("button", { name: /^(Add|Rename|Remove)/ }),
  ).toHaveCount(0);
  await expect(side).toContainText("Only Lee can add or remove people.");
  const how = (device: string, state: string, why = "away") => ({
    device,
    state,
    why,
    expires: Date.now() + 3 * DAY,
  });
  await inTrip(page, {
    mine: true,
    author: "",
    text: "one",
    to: [how(LEE, "delivered"), how(KEY, "delivered")],
  });
  await inTrip(page, {
    mine: true,
    author: "",
    text: "two",
    to: [how(LEE, "delivered"), how(KEY, "waiting")],
  });
  await expect(said.nth(2)).toContainText("Delivered");
  await expect(said.nth(3)).toContainText(
    /Delivered to some\. Waiting for Maya · /,
  );
  await page.screenshot({ path: "target/shots/group.png" });
});

test("somebody is called by name with the keyboard", async ({ page }) => {
  await launch(page);
  await talk(page);
  await trip(page);
  await group(page).click();
  const field = page.getByRole("textbox", { name: "Message to Trip" });
  await field.pressSequentially("Look @");
  const names = page.getByRole("listbox", { name: "People" });
  await expect(names.getByRole("option")).toHaveText([
    /everyone/,
    /Lee/,
    /May M\./,
  ]);
  await field.pressSequentially("ma");
  await expect(names.getByRole("option")).toHaveCount(1);
  await field.press("Enter");
  await expect(field).toHaveValue("Look @May M. ");
  await field.pressSequentially("here");
  await field.press("Enter");
  await expect(log(page).locator(".call-name")).toHaveText("@May M.");
  expect((await asked(page, "message-send"))[0].value.person).toBe("g:1");
});

/** The voice room as the core tells of it. */
const room = (page: Page, change: object | null, rooms: object = {}) =>
  core(
    page,
    (c, { change, rooms }: any) => {
      const was = c.snap.call.room ?? {
        group: "g:1",
        open: true,
        why: null,
        muted: false,
        deaf: false,
        mic: true,
        speaking: [],
        seats: [],
      };
      const room = change && { ...was, ...change };
      c.snap.call = { now: null, room, rooms };
      c.tell("call", c.snap.call);
    },
    { change, rooms },
  );
const snapshots = (page: Page) => core(page, (c: any) => c.snapshots as number);
const seat = (device: string, more = {}) => ({
  device,
  through: null,
  muted: false,
  deaf: false,
  weak: false,
  volume: 1,
  ...more,
});

test("people talk in the room of a group, wherever one is in Bloop", async ({
  page,
}) => {
  const errors = await launch(page);
  await trip(page);
  await core(page, (c) => {
    c.snap.modules = ["message", "interact"];
    c.snap.call = { now: null, room: null, rooms: {} };
  });
  await page.getByRole("button", { name: "Messages", exact: true }).click();
  await group(page).click();
  const top = page.getByRole("region", { name: "Voice room" });
  await expect(top).toContainText("Nobody is in it");
  // Who is inside was asked, and is seen in the list as well.
  await expect
    .poll(async () => (await asked(page, "room")).map((a) => a.value))
    .toContainEqual({ do: "look", group: "g:1" });
  await room(page, null, { "g:1": [KEY] });
  await expect(top).toContainText("Maya is talking");
  await expect(
    page.getByRole("button", { name: /^Group Trip.*1 talking/ }),
  ).toBeVisible();
  await top.getByRole("button", { name: "Join" }).click();
  expect((await asked(page, "room")).at(-1)!.value).toEqual({
    do: "join",
    group: "g:1",
  });
  await room(page, {
    speaking: [KEY],
    seats: [
      seat(KEY),
      seat(LEE, { muted: true }),
      seat("phone", { through: KEY }),
    ],
  });
  const bar = page.getByRole("status", { name: "Voice room" });
  await expect(
    bar.getByRole("button", { name: "Maya, speaking. Volume" }),
  ).toBeVisible();
  await expect(
    bar.getByRole("button", { name: "Lee, muted. Volume" }),
  ).toBeVisible();
  await page.screenshot({ path: "target/shots/voice-room.png" });

  // Who speaks changes all the time, and asks for nothing else.
  const looked = await snapshots(page);
  for (let i = 0; i < 9; i++)
    await room(page, { speaking: i % 2 ? [KEY] : ["", KEY] });
  await expect(bar.getByRole("group", { name: "You, speaking" })).toBeVisible();
  // One may be the window's own look now and then.
  expect((await snapshots(page)) - looked).toBeLessThan(3);

  // Louder, for this person alone, on every device of theirs.
  await top.getByRole("button", { name: /^Maya/ }).click();
  const loud = top.getByRole("slider", { name: "Volume of Maya" });
  await loud.fill("1.5");
  await expect(top.getByText("150 %")).toBeVisible();
  await expect
    .poll(async () => (await asked(page, "sound")).at(-1)?.value)
    .toEqual({ do: "volume", devices: [KEY], volume: 1.5 });
  await loud.press("Escape");
  await expect(loud).toHaveCount(0);

  await bar.getByRole("button", { name: "Mute", exact: true }).click();
  expect((await asked(page, "call-mute")).at(-1)!.value).toBe("on");
  await bar.getByRole("button", { name: "Hear nobody for now" }).click();
  await room(page, { deaf: true, muted: true });
  await expect(bar).toContainText("You hear nobody");
  await expect(bar.getByRole("button", { name: "Unmute" })).toBeVisible();

  // The bar goes along, and leads back.
  await page.getByRole("button", { name: "Send", exact: true }).first().click();
  await expect(bar).toBeVisible();
  await page.screenshot({ path: "target/shots/voice-bar.png" });
  await bar.getByRole("button", { name: "Trip" }).click();
  await expect(
    page.getByRole("heading", { name: "Trip" }).first(),
  ).toBeVisible();
  await bar.getByRole("button", { name: "Leave" }).click();
  expect((await asked(page, "room")).at(-1)!.value).toEqual({ do: "leave" });
  await room(page, { why: "moved" });
  await expect(bar).toContainText("You went on at another device of yours.");
  await room(page, null);
  await expect(bar).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the microphone, the speakers and the key to talk are chosen", async ({
  page,
}) => {
  const errors = await launch(page);
  await trip(page);
  await core(page, (c) => {
    c.snap.modules = ["message", "interact"];
    c.snap.call = { now: null, room: null, rooms: {} };
  });
  await page.getByRole("button", { name: "Messages", exact: true }).click();
  await room(page, { seats: [seat(KEY)] });
  await page.getByRole("button", { name: "Sound settings" }).click();
  const dialog = page.getByRole("dialog", { name: "Sound" });
  const last = async () =>
    (await asked(page, "sound")).filter((a) => a.value.do === "choose").at(-1)
      ?.value;
  await dialog
    .getByRole("combobox", { name: "Microphone" })
    .selectOption("Studio Mic");
  await expect.poll(last).toEqual({
    do: "choose",
    mic: "m1",
    speakers: null,
    raw: false,
    key: null,
  });
  // In a room the meter shows how loud one is.
  await expect(dialog.getByRole("meter")).not.toHaveAttribute(
    "aria-valuenow",
    "0",
  );
  await dialog
    .getByRole("checkbox", { name: "Remove echo and noise" })
    .uncheck();
  await expect.poll(async () => (await last()).raw).toBe(true);
  const hold = dialog.getByRole("checkbox", { name: /key is held/ });
  await hold.click();
  await page.keyboard.press("a");
  await expect(dialog.getByRole("alert")).toContainText("You type with that");
  await page.keyboard.press("F9");
  await expect(dialog.getByRole("alert")).toContainText("Another program");
  await expect(hold).not.toBeChecked();
  await hold.click();
  await page.keyboard.press("Alt+Backquote");
  await expect.poll(async () => (await last()).key).toBe("Alt+Backquote");
  await expect(hold).toBeChecked();
  expect(await last()).toMatchObject({ mic: "m1", raw: true });
  await page.screenshot({ path: "target/shots/sound.png" });
  expect(errors).toEqual([]);
});
