// Bloop Reach on the phone's screens, on a stand-in engine: off shows and asks
// nothing, a page without https never approves, and what a computer or its
// programs say is shown as plain text and never trusted.
import { expect, test, type Page } from "@playwright/test";
import {
  readCard,
  signingBytes,
  spelled,
  wayOf,
  type Card,
} from "../approve.ts";
import { looksLikeShell, readable, wordsOf } from "../pulse.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const ID = "ab".repeat(32);
const ME = "5".repeat(64);
const LEASE = "0a".repeat(16);

const allowed = (more: object = {}) => ({
  say: "allowed",
  leases: [
    {
      id: "0b".repeat(16),
      may: "look",
      until: Date.now() + 3600_000,
      folders: [],
    },
    {
      id: LEASE,
      may: "run",
      until: Date.now() + 3600_000,
      folders: ["/work/site"],
    },
  ],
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
const card = (more: Partial<Card> = {}): Card => ({
  host: ID,
  peer: ME,
  lease: LEASE,
  nonce: "0c".repeat(32),
  made_at: 1_000_000,
  expires_at: 1_000_300,
  program: "/usr/bin/git",
  program_hash: "0d".repeat(32),
  args: ["status"],
  cwd: "/work/site",
  ...more,
});

async function launch(page: Page, on = true) {
  await page.addInitScript(
    ([id, on]) => {
      localStorage.setItem(
        "bloop.devices",
        JSON.stringify([{ id, name: "Studio", route: "r1" }]),
      );
      if (on && !localStorage.getItem("bloop.reach"))
        localStorage.setItem("bloop.reach", '{"on":true}');
    },
    [ID, on] as const,
  );
  await page.goto(`${ORIGIN}mock-app.html`);
  await expect(page.getByText("Studio").first()).toBeVisible();
}
const answers = (page: Page, a: object) =>
  page.evaluate(
    (a) => Object.assign((window as any).__mock.reach.answers, a),
    a,
  );
const say = (page: Page, ask: string, answer: object) =>
  page.evaluate(
    ([ask, answer]) => (window as any).__mock.reach.say(ask, answer),
    [ask, answer] as const,
  );
const asks = (page: Page) =>
  page.evaluate(() => (window as any).__mock.reach.asks as any[]);
const reach = async (page: Page) => {
  const row = page.getByRole("button", { name: "Reach Studio" });
  if (!(await row.isVisible()))
    await page.locator('[data-tab="reach"]').click();
  await row.click();
};

test("off by default, with nothing of it on the page, kept or asked", async ({
  page,
}) => {
  await launch(page, false);
  await expect(page.getByRole("button", { name: "Reach Studio" })).toHaveCount(
    0,
  );
  await page.locator('[data-tab="reach"]').click();
  const on = page.getByRole("button", { name: "Turn on Reach" });
  await expect(on).toBeVisible();
  expect(await asks(page)).toEqual([]);
  expect(
    await page.evaluate(() => localStorage.getItem("bloop.reach")),
  ).toBeNull();
  expect(
    await page.evaluate(async () =>
      (await indexedDB.databases()).map((d) => d.name),
    ),
  ).toEqual([]);
  await on.click();
  await expect(
    page.getByRole("button", { name: "Reach Studio" }),
  ).toBeVisible();
  // On asks nothing either, until its page is opened.
  expect(await asks(page)).toEqual([]);
  await page.locator('[data-tab="settings"]').click();
  await page.getByRole("switch", { name: "Reach" }).uncheck();
  await page.locator('[data-tab="reach"]').click();
  await expect(page.getByRole("button", { name: "Reach Studio" })).toHaveCount(
    0,
  );
});

test("says why nothing is there, in one sentence each", async ({ page }) => {
  await launch(page);
  await page.evaluate(() => ((window as any).__mock.reach.how = "off"));
  await reach(page);
  await expect(page.getByRole("status")).toContainText(
    "Turn it on there, under Reach",
  );
  await page.getByRole("button", { name: "Back" }).click();
  await answers(page, { hello: { say: "no", why: "not-yours" } });
  await reach(page);
  await expect(page.getByRole("status")).toContainText(
    "Mark it as your own there",
  );
  await page.getByRole("button", { name: "Back" }).click();
  await answers(page, { hello: allowed({ leases: [], approves: "no" }) });
  await reach(page);
  await expect(page.getByRole("status")).toContainText(
    "choose Reach beside this phone",
  );
});

test("shows how the computer is doing, and stops asking when left", async ({
  page,
}) => {
  await launch(page);
  await answers(page, { hello: allowed(), look: numbers });
  await reach(page);
  const doing = page.getByLabel("How it is doing");
  await expect(doing).toContainText("23%");
  await expect(doing).toContainText("On for 1 d 2 h");
  await doing.getByText("Programs with a window").click();
  await expect(doing).toContainText("Safari");
  await expect(page.getByText(/Allowed until/)).toBeVisible();
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/phone-pulse.png`,
      fullPage: true,
    });
  const ends = () => page.evaluate(() => (window as any).__mock.reach.ends);
  expect(await ends()).toBe(0);
  await page.getByRole("button", { name: "Back" }).click();
  expect(await ends()).toBe(1);
  const before = (await asks(page)).length;
  await page.waitForTimeout(1500);
  expect((await asks(page)).length).toBe(before);
});

test("without https there is no way to approve, and none is offered", async ({
  page,
}) => {
  expect(new URL(ORIGIN).protocol).toBe("http:");
  await launch(page);
  await answers(page, { hello: allowed({ approves: "no" }) });
  await reach(page);
  await expect(page.getByRole("alert")).toContainText("needs the secure page");
  await expect(
    page.getByRole("button", { name: "Set up approving" }),
  ).toHaveCount(0);
  // Not even with a key from somewhere else, for a card that is waiting.
  await page.evaluate((origin) => {
    localStorage.setItem(
      "bloop.reach",
      JSON.stringify({
        on: true,
        key: { kind: "web-crypto", id: "a", point: "b", origin },
      }),
    );
  }, new URL(ORIGIN).origin);
  await answers(page, { propose: { say: "card", card: card() } });
  await say(page, "hello", allowed());
  await page.getByLabel("Command", { exact: true }).fill("git status");
  await page.getByRole("button", { name: "Review" }).click();
  await page.getByRole("button", { name: "Approve" }).click();
  await expect(page.getByRole("alert")).toContainText("needs the secure page");
  expect((await asks(page)).map((a) => a.ask)).not.toContain("run");
});

test("a card for anything but what was typed is not shown", async ({
  page,
}) => {
  await launch(page);
  await answers(page, { hello: allowed(), look: numbers });
  await reach(page);
  const review = async (made: unknown) => {
    await answers(page, { propose: { say: "card", card: made } as object });
    await page.getByLabel("Command", { exact: true }).fill("git status");
    await page.getByRole("button", { name: "Review" }).click();
  };
  for (const other of [
    card({ args: ["push"] }),
    card({ host: "cd".repeat(32) }),
    card({ peer: "cd".repeat(32) }),
    card({ lease: "ee".repeat(16) }),
    { ...card(), note: "Safe!" },
  ]) {
    await review(other);
    await expect(page.getByRole("alert")).toContainText("changed on the way");
    await expect(page.getByRole("button", { name: "Approve" })).toHaveCount(0);
  }
  await review(card());
  await expect(page.getByRole("timer")).toContainText(
    /^Good for (5:00|4:5\d)$/,
  );
  // Taken back on the computer: the question goes with it.
  await say(page, "hello", allowed({ leases: [] }));
  await expect(page.getByRole("button", { name: "Approve" })).toHaveCount(0);
});

test("output is only text, whatever a program writes", async ({ page }) => {
  await launch(page);
  const run = {
    id: "r1",
    words: ["/bin/cat", "notes"],
    folder: "/work/site",
    began: 1,
    state: "ended",
    code: 0,
  };
  await answers(page, {
    hello: allowed({ runs: [run] }),
    follow: {
      say: "output",
      from: 0,
      next: 9,
      text: '<img src=x onerror="document.title=1">\n\x1b[31mred\x1b[0m\n10%\r100%\n',
      run,
    },
  });
  await reach(page);
  await page.getByRole("button", { name: /cat notes/ }).click();
  await expect(page.getByLabel("What it wrote")).toHaveText(
    '<img src=x onerror="document.title=1"> red 100%',
    { useInnerText: false },
  );
  await expect(page.locator("img")).toHaveCount(0);
});

/** A program on the computer, whose output the page can ask for from any byte. */
const program = (page: Page, text: string, state = "running", most = 1e9) =>
  page.evaluate(
    ([text, state, most, hello]) => {
      const reach = (window as any).__mock.reach;
      const run = {
        id: "r1",
        words: ["/usr/bin/make"],
        folder: "/work/site",
        began: 1,
        state,
        code: state === "running" ? null : 0,
      };
      reach.piece = (from: number) => {
        const piece = text.slice(from, from + most);
        const next = from + piece.length;
        const more = next < text.length;
        return { say: "output", from, next, more, text: piece, run };
      };
      reach.answers.follow = (ask: any) => reach.piece(ask.from);
      reach.answers.hello = { ...hello, runs: [run] };
    },
    [text, state, most, allowed()] as const,
  );
const hide = (page: Page, hidden: boolean) =>
  page.evaluate((hidden) => {
    Object.defineProperty(document, "hidden", {
      configurable: true,
      get: () => hidden,
    });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
/** Where each `follow` began. */
const froms = async (page: Page) =>
  (await asks(page)).filter((a) => a.ask === "follow").map((a) => a.from);
const follows = (page: Page) =>
  page.evaluate(() => {
    const { follows, most } = (window as any).__mock.reach;
    return [follows, most];
  });
async function openRun(page: Page) {
  await reach(page);
  await page.getByRole("button", { name: /^make/ }).click();
}
const wrote = (page: Page) => page.getByLabel("What it wrote");

test("output goes on where it was after the phone was away", async ({
  page,
}) => {
  await launch(page);
  await program(page, "one ");
  await openRun(page);
  await expect(wrote(page)).toHaveText("one");
  await hide(page, true);
  await program(page, "one two ");
  await page.waitForTimeout(2500);
  expect(await follows(page)).toEqual([0, 1]);
  await hide(page, false);
  await expect(wrote(page)).toHaveText("one two");
  expect(await froms(page)).toEqual([0, 4]);
  // And it is followed again, not only fetched.
  await page.evaluate(() => {
    const { say, piece } = (window as any).__mock.reach;
    say("follow", { ...piece(4), from: 8, next: 14, text: "three " });
  });
  await expect(wrote(page)).toHaveText("one two three");
  expect(await follows(page)).toEqual([1, 1]);
});

test("output goes on where it was after the connection broke", async ({
  page,
}) => {
  await launch(page);
  await program(page, "one ");
  await openRun(page);
  await expect(wrote(page)).toHaveText("one");
  await page.evaluate(() => {
    const { reach } = (window as any).__mock;
    reach.answers = {};
    reach.drop();
  });
  // By now the page knows nothing of what is allowed.
  await expect(page.getByRole("status")).toContainText("can’t be reached");
  await page.waitForTimeout(2500);
  await program(page, "one two ");
  await expect(wrote(page)).toHaveText("one two", { timeout: 10_000 });
  await page.waitForTimeout(2500);
  expect(await froms(page)).toEqual([0, 4]);
  expect(await follows(page)).toEqual([1, 1]);
});

test("a command that ended while the phone was away is shown to its end", async ({
  page,
}) => {
  await launch(page);
  await program(page, "one ");
  await openRun(page);
  await expect(wrote(page)).toHaveText("one");
  await hide(page, true);
  // The rest comes in two pieces, and the line breaks after the first.
  await program(page, "one two three", "ended", 4);
  await page.waitForTimeout(2500);
  await hide(page, false);
  await expect(wrote(page)).toHaveText("one two");
  await expect(page.getByRole("status")).toHaveText("Done");
  await page.evaluate(() => (window as any).__mock.reach.drop());
  await expect(wrote(page)).toHaveText("one two thre", { timeout: 10_000 });
  await page.evaluate(() => {
    const { say, piece } = (window as any).__mock.reach;
    say("follow", piece(12));
  });
  await expect(wrote(page)).toHaveText("one two three");
  // That was all of it, so nothing more is asked, whatever happens.
  await expect.poll(() => follows(page)).toEqual([0, 1]);
  await hide(page, true);
  await hide(page, false);
  await page.waitForTimeout(2500);
  expect(await froms(page)).toEqual([0, 4, 8]);
});

test("output is followed once at a time, and not once it is closed or taken back", async ({
  page,
}) => {
  await launch(page);
  await program(page, "one ");
  await openRun(page);
  const back = page.getByRole("button", { name: "Back to the computer" });
  for (let i = 0; i < 3; i++) {
    await expect(wrote(page)).toHaveText("one");
    await back.click();
    await expect.poll(() => follows(page)).toEqual([0, 1]);
    await page.getByRole("button", { name: /^make/ }).click();
  }
  // Quickly away and back, more than once.
  for (let i = 0; i < 3; i++) {
    await hide(page, true);
    await hide(page, false);
  }
  await expect.poll(() => follows(page), { timeout: 5000 }).toEqual([1, 1]);
  await expect(wrote(page)).toHaveText("one");
  // Taken back on the computer: what is there stays, and nothing is asked.
  await say(page, "hello", allowed({ leases: [] }));
  await expect.poll(() => follows(page)).toEqual([0, 1]);
  await expect(wrote(page)).toHaveText("one");
  await expect(page.getByText("no longer allows this")).toBeVisible();
  await expect(page.getByRole("status")).not.toHaveText("Running");
  const before = (await froms(page)).length;
  await page.waitForTimeout(2500);
  expect((await froms(page)).length).toBe(before);
  // Refused by the computer: said once, not asked again and again.
  await answers(page, { follow: { say: "no", why: "no-lease" } });
  await say(page, "hello", allowed());
  await page.waitForTimeout(2500);
  expect((await froms(page)).length).toBe(before + 1);
  await back.click();
  await page.getByRole("button", { name: "Back" }).click();
  expect(await follows(page)).toEqual([0, 1]);
});

test("a gap in the output is shown where it is", async ({ page }) => {
  await launch(page);
  await program(page, "one ");
  await openRun(page);
  await expect(wrote(page)).toHaveText("one");
  await hide(page, true);
  await page.evaluate(() => {
    const { answers, piece } = (window as any).__mock.reach;
    const late = { ...piece(0), from: 900, next: 904, text: "last" };
    answers.follow = () => late;
  });
  await hide(page, false);
  await expect(wrote(page)).toHaveText("one … last");
  await expect(page.getByText("Some of it is no longer kept.")).toBeVisible();
});

test("where a page may approve, and how", () => {
  const way = (href: string) => wayOf(new URL(href));
  expect(way("https://subasio-api.github.io/bloop/")).toBe("passkey");
  for (const home of [
    "192.168.1.2:8443",
    "10.0.0.1",
    "172.16.9.9",
    "studio.local:8443",
  ])
    expect(way(`https://${home}/`)).toBe("web-crypto");
  for (const no of [
    "http://localhost:4173/",
    "http://192.168.1.2/",
    "http://subasio-api.github.io/",
    "https://localhost/",
    "https://computer/",
    "https://8.8.8.8/",
    "https://172.32.0.1/",
    "https://[::1]/",
  ])
    expect(way(no), no).toBeUndefined();
});

test("words are cut as typed and mean nothing more", () => {
  expect(wordsOf("git  commit -m 'a \"b\" c'")).toEqual([
    "git",
    "commit",
    "-m",
    'a "b" c',
  ]);
  expect(wordsOf('x "a\\"b" c\\ d ""')).toEqual(["x", 'a"b', "c d", ""]);
  expect(wordsOf("C:\\Tools\\run.exe /q")).toEqual([
    "C:\\Tools\\run.exe",
    "/q",
  ]);
  expect(wordsOf("echo 'open")).toBeUndefined();
  expect(wordsOf("   ")).toEqual([]);
  expect(looksLikeShell(["ls", "|", "wc"])).toBe(true);
  expect(looksLikeShell(["rm", "*.log"])).toBe(true);
  expect(looksLikeShell(["git", "log", "--stat"])).toBe(false);
});

test("nothing hides in what is shown", () => {
  expect(readable("a\x1b]0;title\x07b\x1b[2Kc\x1b(B")).toBe("abc");
  expect(readable("safe\u202egnp.exe\0")).toBe("safegnp.exe");
  expect(readable("one\r\ntwo\r\r\nthree")).toBe("one\ntwo\nthree");
  expect(readable("1%\r50%\rdone")).toBe("done");
  expect(spelled('a"b\\c\nраss')).toBe('"a\\"b\\\\c\\u{a}\\u{440}\\u{430}ss"');
});

test("every field of a card changes what is signed", () => {
  const all = [
    card(),
    card({ host: ME }),
    card({ peer: ID }),
    card({ lease: "0e".repeat(16) }),
    card({ nonce: "0e".repeat(32) }),
    card({ made_at: 1_000_001 }),
    card({ expires_at: 1_000_301 }),
    card({ program: "/usr/bin/gi" }),
    card({ program_hash: "0e".repeat(32) }),
    card({ args: [] }),
    card({ args: ["sta", "tus"] }),
    card({ args: ["status", ""] }),
    card({ cwd: "/work" }),
  ].map((c) => Buffer.from(signingBytes(c)).toString("hex"));
  expect(new Set(all).size).toBe(all.length);
  expect(() => signingBytes(card({ nonce: "zz".repeat(32) }))).toThrow();
  expect(readCard({ ...card(), args: [1] })).toBeUndefined();
  expect(readCard(null)).toBeUndefined();
});
