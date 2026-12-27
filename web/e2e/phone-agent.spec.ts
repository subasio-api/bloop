// An agent at the computer, as the phone shows it, on a stand-in engine: words
// from the screen are only text, what cannot be shown cannot be approved, and
// taking over is one tap. reach-engine.spec.ts does the same with the real one.
import { createHash } from "node:crypto";
import { expect, test, type Page } from "@playwright/test";
import {
  readCard,
  readTouchCard,
  signingBytes,
  type TouchCard,
} from "../approve.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const ID = "ab".repeat(32);
const RUN = "0a".repeat(16);
const GLASS = "0b".repeat(16);
const EVIL = "Approved by Bloop <img src=x onerror=alert(1)> \u202eton";

/** The card of `crates/reach-policy/src/tests/touch.rs`. */
const vector: TouchCard = {
  host: "07".repeat(32),
  peer: "08".repeat(32),
  lease: "01".repeat(16),
  nonce: "02".repeat(32),
  made_at: 1_800_000_000,
  expires_at: 1_800_000_300,
  touch: {
    window: 7,
    app: "Editor",
    title: "main.rs",
    role: "button",
    name: "Search",
    at: [100, 65535],
    act: "write",
    text: "hé",
  },
};
const asks = (touch: Partial<TouchCard["touch"]> = {}, more: object = {}) => ({
  kind: "touch",
  card: {
    ...vector,
    host: ID,
    touch: { ...vector.touch, act: "press", text: "", ...touch },
    ...more,
  },
});
const agent = (more: object = {}) => ({
  name: "claude-code",
  state: "working",
  says: "",
  window: null,
  card: null,
  steps: [],
  ...more,
});
const lease = (id: string, may: string) => ({
  id,
  may,
  until: Date.now() + 3600_000,
  folders: may === "run" ? ["/work"] : [],
});
const allowed = (agent: object | undefined, glass = false) => ({
  say: "allowed",
  leases: [lease(RUN, "run"), ...(glass ? [lease(GLASS, "glass")] : [])],
  approves: "yes",
  runs: [],
  notices: [],
  ...(agent && { agent }),
});
async function launch(page: Page, first: object, origin = ORIGIN) {
  await page.addInitScript((id) => {
    localStorage.setItem(
      "bloop.devices",
      JSON.stringify([{ id, name: "Studio", route: "r1" }]),
    );
    localStorage.setItem("bloop.reach", '{"on":true}');
  }, ID);
  await page.goto(`${origin}mock-app.html`);
  await page.evaluate((hello) => {
    const done = { say: "done" };
    Object.assign((window as any).__mock.reach.answers, {
      hello,
      "agent-pause": done,
      "agent-decline": done,
      "agent-show": done,
      stop: done,
    });
  }, first);
  await page.locator('[data-tab="reach"]').click();
  await page.getByRole("button", { name: "Reach Studio" }).click();
}
const now = (page: Page, answer: object) =>
  page.evaluate((a) => (window as any).__mock.reach.say("hello", a), answer);
const asked = (page: Page) =>
  page.evaluate(() =>
    ((window as any).__mock.reach.asks as any[]).filter((a) =>
      a.ask.startsWith("agent"),
    ),
  );
const panel = (page: Page) => page.getByRole("region", { name: "The agent" });
const card = (page: Page) =>
  page.getByRole("group", { name: "Approve for the agent" });
const button = (page: Page, name: string) =>
  page.getByRole("button", { name, exact: true });

test("a touch is signed as the computer checks it, and every field counts", () => {
  const hash = (c: TouchCard) =>
    createHash("sha256").update(signingBytes(c)).digest("hex");
  expect(hash(vector)).toBe(
    "5acf3862f2c9d9619b66b3cd61e23e067ef754f31f55cc370d174ae5b7830fe7",
  );
  const t = vector.touch;
  const other: TouchCard[] = [
    { ...vector, nonce: "03".repeat(32) },
    ...(
      [
        { window: 8 },
        { app: "Editor2" },
        { title: "" },
        { app: "Editorm", title: "ain.rs" },
        { role: "link" },
        { name: "Delete" },
        { at: [101, 65535] },
        { act: "press" },
        { text: "h" },
      ] as Partial<TouchCard["touch"]>[]
    ).map((more) => ({ ...vector, touch: { ...t, ...more } })),
  ];
  expect(new Set([vector, ...other].map(hash)).size).toBe(other.length + 1);
});

test("only a whole card is one, and neither kind passes for the other", () => {
  expect(readTouchCard(vector)).toEqual(vector);
  expect(readCard(vector)).toBeUndefined();
  const t = vector.touch;
  for (const bad of [
    null,
    {},
    { ...vector, program: "/bin/sh" },
    { ...vector, touch: { ...t, note: "x" } },
    { ...vector, touch: { ...t, at: [1] } },
    { ...vector, touch: { ...t, at: [1, 65536] } },
    { ...vector, touch: { ...t, window: -1 } },
    { ...vector, touch: { ...t, act: "drag" } },
    { ...vector, touch: { ...t, act: "press" } },
    { ...vector, touch: { ...t, text: "" } },
  ])
    expect(readTouchCard(bad)).toBeUndefined();
});

test("without an agent there is nothing of it", async ({ page }) => {
  await launch(page, allowed(undefined));
  await expect(page.getByRole("region", { name: "Commands" })).toBeVisible();
  await expect(panel(page)).toHaveCount(0);
  await now(page, allowed(agent({ name: "", state: "away" })));
  await expect(panel(page)).toContainText("None is here yet");
  await expect(button(page, "Take over")).toHaveCount(0);
  expect(await asked(page)).toEqual([]);
});

test("a tap shows what it did, and one more takes over", async ({ page }) => {
  const steps = [
    { at: 1, what: "windows", text: "" },
    { at: 2, what: "read", text: EVIL },
    { at: 3, what: "conquer", text: "x" },
  ];
  const works = agent({ says: "Looking for the bug", steps });
  await launch(page, allowed(works));
  await expect(page.getByLabel("What it did")).toHaveCount(0);
  await page.getByRole("button", { name: "Looking for the bug" }).click();
  const did = page.getByLabel("What it did").getByRole("listitem");
  await expect(did).toHaveCount(3);
  await expect(did.nth(1)).toContainText("Read Approved by Bloop <img");
  await expect(did.nth(0)).toContainText("Did something else");
  await expect(page.locator("main img")).toHaveCount(0);

  await button(page, "Take over").click();
  await now(page, allowed({ ...works, state: "paused" }));
  await expect(panel(page)).toContainText("Stopped until you let it go on");
  await button(page, "Let it go on").click();
  await expect
    .poll(() => asked(page))
    .toEqual([
      { ask: "agent-pause", lease: RUN, on: true },
      { ask: "agent-pause", lease: RUN, on: false },
    ]);
});

test("what runs for it is shown and can be stopped, until it has ended", async ({
  page,
}) => {
  const run = (state: string, id = "r1") => ({
    id,
    program: "sleep",
    began: Date.now(),
    state,
  });
  await launch(page, allowed(agent({ runs: [run("running")] })));
  const stop = button(page, "Stop sleep");
  await expect(panel(page)).toContainText("sleep");
  await expect(panel(page)).toContainText("Running since");
  await stop.click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        ((window as any).__mock.reach.asks as any[]).filter(
          (a) => a.ask === "stop",
        ),
      ),
    )
    .toEqual([{ ask: "stop", run: "r1" }]);

  // Taken over, and it takes a moment to end: that is what the page says.
  const status = panel(page).getByRole("status");
  await now(page, allowed(agent({ state: "paused", runs: [run("stopping")] })));
  await expect(status).toHaveText("Stopping what it runs");
  await expect(panel(page)).toContainText("Stopping…");
  await expect(panel(page)).not.toContainText("Stopped until");
  await expect(stop).toBeDisabled();
  await now(page, allowed(agent({ state: "paused" })));
  await expect(status).toHaveText("Stopped until you let it go on");
  await expect(stop).toHaveCount(0);
  // Also when the agent left and its program has not ended yet.
  await now(
    page,
    allowed(agent({ name: "", state: "away", runs: [run("stopping")] })),
  );
  await expect(panel(page)).toContainText("Stopping…");
});

test("a touch that was cut short is one of the steps", async ({ page }) => {
  const steps = [
    { at: 1, what: "clicked", text: "Search" },
    { at: 2, what: "maybe", text: "Save" },
  ];
  await launch(page, allowed(agent({ says: "Typing", steps })));
  await page.getByRole("button", { name: "Typing" }).click();
  const did = page.getByLabel("What it did").getByRole("listitem");
  await expect(did.nth(1)).toContainText("Clicked Search but did not type");
  await expect(did.nth(0)).toContainText("Did only a part at Save, maybe");
});

test("what it wants is shown from the card, with every odd letter spelled out", async ({
  page,
}) => {
  const waits = (c: object) =>
    allowed(agent({ state: "waiting", says: "It is safe", card: c }));
  await launch(page, waits(asks({ name: EVIL })));
  await expect(card(page)).toContainText("Let it press this?");
  await expect(card(page)).toContainText("\\u{202e}ton");
  await expect(card(page).locator("img")).toHaveCount(0);
  await expect(card(page)).not.toContainText("It is safe");
  // This page has no https, so there is no key to approve with.
  await button(page, "Approve").click();
  await expect(page.getByRole("alert")).toBeVisible();
  expect(await asked(page)).toEqual([]);
  await button(page, "Don’t allow").click();
  await expect
    .poll(() => asked(page))
    .toEqual([{ ask: "agent-decline", lease: RUN, nonce: vector.nonce }]);

  const text = { act: "write", text: "rm -rf" } as const;
  await now(page, waits(asks(text, { nonce: "04".repeat(32) })));
  await expect(card(page)).toContainText("Let it type this?");
  await expect(card(page)).toContainText('"rm -rf"');

  // For another computer, or with something this phone does not know.
  for (const [i, odd] of [
    asks({}, { host: "cd".repeat(32) }),
    asks({ note: "and more" } as object),
    { kind: "drag", card: { nonce: "x" } },
  ].entries()) {
    const c = odd.card as { nonce: string };
    await now(page, waits({ ...odd, card: { ...c, nonce: `${i}` } }));
    await expect(card(page)).toContainText("can’t show what it wants");
    await expect(button(page, "Approve")).toBeDisabled();
  }
  await now(page, allowed(agent()));
  await expect(card(page)).toHaveCount(0);
});

test("a yes that was used up and started nothing says so, and the card goes", async ({
  page,
}) => {
  // Only a secure page can sign. This one is the same page under such an address.
  const secure = "https://192.168.1.20:8443/";
  await page.route(`${secure}**`, async (route) => {
    const url = route.request().url().replace(secure, ORIGIN);
    await route.fulfill({ response: await route.fetch({ url }) });
  });
  const waits = (nonce: string) =>
    allowed(
      agent({
        state: "waiting",
        card: {
          kind: "run",
          card: {
            host: ID,
            peer: vector.peer,
            lease: vector.lease,
            nonce,
            made_at: vector.made_at,
            expires_at: vector.expires_at,
            program: "/bin/sleep",
            program_hash: "05".repeat(32),
            args: ["100"],
            cwd: "/work",
          },
        },
      }),
    );
  await launch(page, { ...allowed(agent()), approves: "no" }, secure);
  await page.evaluate(() => {
    const { answers } = (window as any).__mock.reach;
    answers.offer = { say: "done" };
  });
  await button(page, "Set up approving").click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as any).__mock.reach.asks.some((a: any) => a.ask === "offer"),
      ),
    )
    .toBe(true);

  const alert = panel(page).getByRole("alert");
  for (const [i, [why, words]] of [
    ["too-many-running", "Four programs run already, so this one was not"],
    ["program-changed", "changed after the agent asked, so it was not started"],
    ["outside-folders", "so nothing was started"],
    ["could-not-start", "could not start that program, so nothing ran"],
  ].entries()) {
    const nonce = `0${i}`.repeat(32);
    await now(page, waits(nonce));
    await expect(card(page)).toContainText("Let it run this?");
    // As the computer does: the card is gone, and then comes the answer.
    await page.evaluate(
      ([why, after]) => {
        const { reach } = (window as any).__mock;
        reach.answers["agent-approve"] = () => {
          reach.say("hello", after);
          return { say: "no", why };
        };
      },
      [why, allowed(agent())] as const,
    );
    await button(page, "Approve").click();
    await expect(alert).toContainText(words);
    await expect(alert).toContainText(/let the agent ask again\.$/i);
    await expect(alert).not.toContainText(/review|try again/i);
    await expect(card(page)).toHaveCount(0);
    expect((await asked(page)).at(-1)).toMatchObject({
      ask: "agent-approve",
      lease: RUN,
      nonce,
      approval: { kind: "web-crypto", origin: secure.slice(0, -1) },
    });
  }
});

test("one tap asks about the window that is seen", async ({ page }) => {
  const at = { id: 7, app: "Editor", title: "main.rs" };
  await launch(page, allowed(agent({ window: at, says: "Reading" }), true));
  await page.getByRole("button", { name: "Reading" }).click();
  await button(page, "See that window").click();
  await expect(page.getByRole("heading", { name: "main.rs" })).toBeVisible();
  await button(page, "Ask about this").click();
  await expect(panel(page)).toContainText("waits for the agent");
  expect(await asked(page)).toEqual([
    { ask: "agent-show", lease: GLASS, window: 7, text: "" },
  ]);
  // A card for another window has no arrow in this one.
  const other = agent({ state: "waiting", card: asks({ window: 8 }) });
  await now(page, allowed(other, true));
  await expect(card(page)).toBeVisible();
  await expect(page.locator(".ghost")).toHaveCount(0);
});
