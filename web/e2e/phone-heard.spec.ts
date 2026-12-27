// Offline checks of replies and quick notes a computer sends to the phone.
// The engine reads each on its own connection and asks the page whether to
// keep it (see `take_note` in crates/phone). mock-app.html runs the app's own
// Shell on a stand-in engine: a check hands the page what the engine would,
// and reads back the page's answer, which the engine passes to the computer.
// No socket opens. This proves the rules and the screens, not a note crossing
// a real network.
import { expect, test, type Page } from "@playwright/test";
import {
  QUICK_NOTES,
  REPLIES,
  admit,
  dismissNote,
  forgetReplies,
  hear,
  quickNotes,
  remember,
  said,
} from "../reply.tsx";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const STRANGER = "ef".repeat(32);
const ID = "c".repeat(64);
const SENT = "d".repeat(64);
const OTHER = "e".repeat(64);

test.describe("what a computer may write here", () => {
  const knows = (device: string, re: string) => device === "mac1" && re === ID;
  const saved = ["mac1", "pc1"];

  test("a reply needs a saved computer and a transfer with it", () => {
    const reply = { state: "Reply" as const, from: "mac1", transfer: ID };
    expect(admit({ ...reply, message: "Got it" }, saved, knows)).toBe("reply");
    // Not saved here, another computer, another transfer, or a bad id.
    expect(admit({ ...reply, from: "kim", message: "hi" }, saved, knows)).toBeUndefined();
    expect(admit({ ...reply, from: "pc1", message: "hi" }, saved, knows)).toBeUndefined();
    expect(admit({ ...reply, transfer: OTHER, message: "hi" }, saved, knows)).toBeUndefined();
    expect(
      admit({ ...reply, transfer: "../history", message: "hi" }, saved, () => true),
    ).toBeUndefined();
    // Text is checked again: empty, too long or not text is refused.
    expect(admit({ ...reply, message: "   " }, saved, knows)).toBeUndefined();
    expect(admit({ ...reply, message: "x".repeat(501) }, saved, knows)).toBeUndefined();
    expect(admit({ ...reply }, saved, knows)).toBeUndefined();
    expect(
      admit({ ...reply, message: 7 } as unknown as typeof reply, saved, knows),
    ).toBeUndefined();
    // Anything that is neither a reply nor a quick note is refused.
    expect(
      admit({ state: "Complete", from: "mac1", message: "hi" } as never, saved, knows),
    ).toBeUndefined();
  });

  test("a computer's replies join the thread and share its cap", () => {
    const from = "mac1";
    expect(hear({ state: "Reply", from, transfer: ID, message: " Missing slide 4 " }, saved, knows, 5)).toBe(true);
    expect(said(from, ID)).toEqual([{ at: 5, text: "Missing slide 4", mine: false }]);
    for (let i = 1; i < REPLIES; i++) remember(from, ID, { at: i, text: `r${i}` });
    expect(said(from, ID)).toHaveLength(REPLIES);
    expect(hear({ state: "Reply", from, transfer: ID, message: "one more" }, saved, knows)).toBe(false);
    expect(said(from, ID)).toHaveLength(REPLIES);
    forgetReplies(from);
    expect(said(from, ID)).toEqual([]);
  });

  test("quick notes are capped per computer and go with it", () => {
    const note = (from: string, message = "Leaving in 5") =>
      hear({ state: "Note", from, message }, saved, knows);
    expect(note("kim")).toBe(false);
    expect(hear({ state: "Note", from: "mac1", transfer: ID, message: "hi" }, saved, knows)).toBe(false);
    for (let i = 0; i < QUICK_NOTES; i++) expect(note("mac1")).toBe(true);
    expect(note("mac1")).toBe(false);
    expect(note("pc1"), "each computer has its own room").toBe(true);
    // Dismissing one makes room again.
    dismissNote(quickNotes().find((n) => n.device === "mac1")!.id);
    expect(note("mac1")).toBe(true);
    forgetReplies("mac1");
    expect(quickNotes().map((n) => n.device)).toEqual(["pc1"]);
    forgetReplies("pc1");
    expect(quickNotes()).toEqual([]);
  });
});

type Mock = { push(change: object): boolean | void };

async function open(page: Page, history: object[] = []) {
  await page.addInitScript(
    ({ mac, history }) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
      if (localStorage.getItem("bloop.history") === null)
        localStorage.setItem("bloop.history", JSON.stringify(history));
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
    },
    { mac: MAC, history },
  );
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  return errors;
}
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c) ?? null,
    change,
  );
/** Everything the page stored, as one string. */
const storage = (page: Page) =>
  page.evaluate(() => JSON.stringify({ ...localStorage }));
const noSideways = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
const reply = (re: string, message: string, from = MAC.id) => ({
  state: "Reply",
  from,
  transfer: re,
  message,
});

for (const [label, width, height] of [
  ["320", 320, 640],
  ["375", 375, 812],
  ["1280", 1280, 800],
] as const) {
  test(`a computer's replies and notes show on the phone at ${label} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    // An earlier send to the Mac, named by its transfer id.
    const errors = await open(page, [
      {
        id: "out-1",
        at: Date.now() - 60_000,
        sending: true,
        device: MAC.id,
        name: MAC.name,
        names: ["slides.pdf"],
        count: 1,
        total: 5,
        state: "Complete",
        re: SENT,
      },
    ]);
    await push(page, {
      id: "in-1",
      state: "Request",
      from: MAC.id,
      files: [{ name: "r.txt", size: 3 }],
      total: 3,
      transfer: ID,
    });
    await expect(page.getByRole("button", { name: "Accept" })).toBeVisible();

    // A reply from the Mac about this request shows on the card at once.
    expect(await push(page, reply(ID, "Missing slide 4"))).toBe(true);
    const thread = page.getByRole("list", { name: "Replies with MacBook" });
    await expect(thread.locator('[data-mine="false"]')).toContainText(
      "MacBook Missing slide 4",
    );
    // Not saved here, or about a transfer this phone never had: refused,
    // and nothing shows.
    expect(await push(page, reply(ID, "let me in", STRANGER))).toBe(false);
    expect(await push(page, reply(OTHER, "not yours"))).toBe(false);
    // Markup is plain text.
    expect(await push(page, reply(ID, "<b>also</b> slide 5"))).toBe(true);
    await expect(thread.getByRole("listitem")).toHaveCount(2);
    await expect(thread).toContainText("<b>also</b> slide 5");
    await expect(thread.locator("b")).toHaveCount(0);
    await expect(page.getByText("let me in")).toHaveCount(0);

    // Accepted and complete, the row keeps the thread and a Reply field.
    await page.getByRole("button", { name: "Accept" }).click();
    await push(page, { id: "in-1", state: "Complete", done: 3, total: 3 });
    const row = page.locator("section.transfer");
    await expect(row.getByRole("list", { name: "Replies with MacBook" })).toContainText(
      "Missing slide 4",
    );
    await expect(row.getByRole("textbox", { name: "Reply to MacBook" })).toBeVisible();

    // A reply about the earlier send is kept against its recent entry.
    expect(await push(page, reply(SENT, "Got the slides"))).toBe(true);
    const recent = page.getByRole("region", { name: "Recent" });
    await expect(recent.locator('[data-replied="out-1"]')).toHaveText(
      "MacBook replied. Open Details to read it.",
    );
    const sent = recent.locator('[data-detail="out-1"]');
    await sent.getByText("Details").click();
    await expect(sent.getByRole("list", { name: "Replies with MacBook" })).toContainText(
      "Got the slides",
    );

    // A quick note about no transfer shows on its own, until dismissed.
    expect(
      await push(page, { state: "Note", from: MAC.id, message: "Leaving in 5\nback at 6" }),
    ).toBe(true);
    expect(
      await push(page, { state: "Note", from: STRANGER, message: "spam" }),
    ).toBe(false);
    const notes = page.getByRole("region", { name: "Notes" });
    await expect(notes).toContainText("From MacBook");
    await expect(notes).toContainText("Leaving in 5");
    await expect(notes.locator("[data-note]")).toHaveCount(1);

    // Nothing a computer wrote was stored, nor became a transfer.
    const kept = await storage(page);
    for (const text of ["Missing slide", "Got the slides", "Leaving in 5", "spam"])
      expect(kept).not.toContain(text);
    await expect(page.locator("section.transfer")).toHaveCount(1);

    expect(await noSideways(page)).toBe(false);
    await page.getByRole("button", { name: "Dismiss note from MacBook" }).click();
    await expect(notes).toHaveCount(0);
    expect(errors).toEqual([]);
  });
}

test("a disconnected computer's notes and replies go with it", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page, [
    {
      id: "out-1",
      at: Date.now() - 60_000,
      sending: true,
      device: MAC.id,
      name: MAC.name,
      names: ["slides.pdf"],
      count: 1,
      total: 5,
      state: "Complete",
      re: SENT,
    },
  ]);
  expect(await push(page, { state: "Note", from: MAC.id, message: "hello" })).toBe(true);
  expect(await push(page, reply(SENT, "thanks"))).toBe(true);
  await expect(page.getByRole("region", { name: "Notes" })).toBeVisible();
  await page.getByRole("button", { name: "More about MacBook" }).click();
  await page.getByRole("button", { name: "Disconnect MacBook" }).click();
  await page.getByRole("button", { name: "Confirm disconnect MacBook" }).click();
  // Gone from here, a computer's notes are refused, as from any stranger.
  expect(await push(page, { state: "Note", from: MAC.id, message: "again" })).toBe(false);
  expect(await push(page, reply(SENT, "again"))).toBe(false);
  await expect(page.getByText("hello")).toHaveCount(0);
  expect(errors).toEqual([]);
});
