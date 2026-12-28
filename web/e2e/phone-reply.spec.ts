// Offline checks of replies written on the phone: the inline Reply field on an
// incoming request and inside a recent entry. mock-app.html runs the app's own
// Shell on a stand-in engine that records what a reply hands the engine; no
// socket opens. This proves the screens, the rules and what is stored, not a
// reply reaching a real computer.
import { expect, test, type Page } from "@playwright/test";
import { describe, load } from "../history.ts";
import {
  REPLIES,
  REPLY,
  forgetReplies,
  isTransfer,
  problem,
  remember,
  said,
} from "../reply.tsx";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const ID = "c".repeat(64);

test.describe("reply rules", () => {
  test("a reply is trimmed, counted in characters and never cut short", () => {
    expect(problem("")).toBe("Write something first.");
    expect(problem("  \n ")).toBe("Write something first.");
    expect(problem("  Got it, thanks ")).toBeUndefined();
    expect(problem("x".repeat(REPLY))).toBeUndefined();
    expect(problem("x".repeat(REPLY + 1))).toBe(
      `Keep it under ${REPLY} characters.`,
    );
    // Characters, as the engine counts them, not UTF-16 units.
    expect(problem("😀".repeat(REPLY))).toBeUndefined();
  });

  test("only a transfer id the engine could report is replied to", () => {
    expect(isTransfer(ID)).toBe(true);
    expect(isTransfer(ID.toUpperCase())).toBe(false);
    expect(isTransfer(ID + "0")).toBe(false);
    expect(isTransfer("../".repeat(22).slice(0, 64))).toBe(false);
    expect(isTransfer(undefined)).toBe(false);
  });

  test("threads are capped and go with their computer", () => {
    for (let i = 0; i < REPLIES + 3; i++)
      remember("mac", ID, { at: i, text: `r${i}` });
    expect(said("mac", ID)).toHaveLength(REPLIES);
    expect(said("mac", ID)[0].text).toBe("r0");
    remember("pc", ID, { at: 1, text: "other computer" });
    forgetReplies("mac");
    expect(said("mac", ID)).toEqual([]);
    expect(said("pc", ID)).toHaveLength(1);
  });

  test("an entry keeps the transfer id, never reply text", () => {
    const mac = { id: "mac", name: "MacBook" };
    const t = { id: "x", state: "Complete", sending: false, total: 3 };
    expect(describe(t, mac, ["r.txt"], 1, { re: ID })!.re).toBe(ID);
    expect("re" in describe(t, mac, ["r.txt"], 1, { re: "nope" })!).toBe(false);
    const base = {
      at: 1,
      sending: true,
      device: "mac",
      name: "MacBook",
      names: ["a.jpg"],
      count: 1,
      total: 5,
      state: "Complete",
    };
    const [a, b] = load([
      { ...base, id: "a", re: ID, replies: ["kept?"] },
      { ...base, id: "b", re: "<b>x</b>" },
    ]);
    expect(a.re).toBe(ID);
    expect("replies" in a).toBe(false);
    expect("re" in b).toBe(false);
  });
});

type Mock = {
  push(change: object): void;
  asked: string[];
  replies: { route: string; re: string; text: string }[];
  refuse: string;
};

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
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );
const replies = (page: Page) =>
  page.evaluate(() => [
    ...(window as unknown as { __mock: Mock }).__mock.replies,
  ]);
const refuse = (page: Page, why: string) =>
  page.evaluate(
    (w) => void ((window as unknown as { __mock: Mock }).__mock.refuse = w),
    why,
  );
const stored = (page: Page) =>
  page.evaluate(() =>
    JSON.parse(localStorage.getItem("bloop.history") ?? "[]"),
  );
const noSideways = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > innerWidth);

for (const [label, width, height] of [
  ["320", 320, 640],
  ["375", 375, 812],
  ["1280", 1280, 800],
] as const) {
  test(`a reply goes from the request and from the recent entry at ${label} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await push(page, {
      id: "in-1",
      state: "Request",
      from: MAC.id,
      files: [{ name: "r.txt", size: 3 }],
      total: 3,
      transfer: ID,
    });
    const field = page.getByRole("textbox", { name: "Reply to MacBook" });
    const send = page.getByRole("button", { name: "Reply", exact: true });
    await expect(field).toBeVisible();

    // Nothing to send says so, and nothing reaches the engine.
    await send.click();
    await expect(page.locator("[data-reply]").getByRole("alert")).toHaveText(
      "Write something first.",
    );
    expect(await replies(page)).toEqual([]);

    await field.fill("  Got it, thanks ");
    await send.click();
    await expect(
      page.getByRole("list", { name: "Replies with MacBook" }),
    ).toContainText("Got it, thanks");
    await expect(field).toHaveValue("");
    expect(await replies(page)).toEqual([
      { route: MAC.route, re: ID, text: "Got it, thanks" },
    ]);

    // A reply the computer did not keep stays in the field, with the reason.
    await refuse(page, "Not delivered. Try again.");
    await field.fill("Missing slide 4");
    await send.click();
    await expect(page.locator("[data-reply]").getByRole("alert")).toHaveText(
      "Not delivered. Try again.",
    );
    await expect(field).toHaveValue("Missing slide 4");
    expect(await replies(page)).toHaveLength(1);
    await refuse(page, "");

    // The request is answered as before.
    await page.getByRole("button", { name: "Accept" }).click();
    await push(page, { id: "in-1", state: "Complete", done: 3, total: 3 });
    await page
      .getByRole("button", { name: "Remove r.txt from the list" })
      .click();
    await page.getByRole("button", { name: "Confirm remove r.txt" }).click();

    // The recent entry names the transfer; reply text is never stored.
    const saved = await stored(page);
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({ id: "in-1", re: ID, device: MAC.id });
    expect(JSON.stringify(saved)).not.toContain("Got it");

    const recent = page.getByRole("region", { name: "Recent" });
    const entry = recent.locator('[data-detail="in-1"]');
    await expect(entry.getByRole("textbox")).toBeHidden();
    await entry.getByText("Details").click();
    // What was replied on the request is still shown during this visit.
    const thread = entry.getByRole("list", { name: "Replies with MacBook" });
    await expect(thread).toContainText("Got it, thanks");
    await entry
      .getByRole("textbox", { name: "Reply to MacBook" })
      .fill("<b>Sent</b> the rest");
    await entry.getByRole("button", { name: "Reply", exact: true }).click();
    await expect(thread.getByRole("listitem")).toHaveCount(2);
    await expect(thread).toContainText("<b>Sent</b> the rest");
    await expect(thread.locator("b")).toHaveCount(0);
    expect((await replies(page)).at(-1)).toEqual({
      route: MAC.route,
      re: ID,
      text: "<b>Sent</b> the rest",
    });
    expect(JSON.stringify(await stored(page))).not.toContain("Sent");

    expect(await noSideways(page)).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("after a reload the entry and its Reply field remain, reply text does not", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  const errors = await open(page, [
    {
      id: "kept",
      at: Date.now() - 60_000,
      sending: true,
      device: MAC.id,
      name: MAC.name,
      names: ["a.jpg"],
      count: 1,
      total: 5,
      state: "Complete",
      re: ID,
    },
  ]);
  const recent = page.getByRole("region", { name: "Recent" });
  let entry = recent.locator('[data-detail="kept"]');
  await entry.getByText("Details").click();
  await entry
    .getByRole("textbox", { name: "Reply to MacBook" })
    .fill("Got it, thanks");
  await entry.getByRole("button", { name: "Reply", exact: true }).click();
  await expect(
    entry.getByRole("list", { name: "Replies with MacBook" }),
  ).toContainText("Got it, thanks");

  await page.reload();
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: Mock }).__mock?.push ===
      "function",
  );
  // The entry is still listed, with the transfer id, and can be replied to again.
  const saved = await stored(page);
  expect(saved).toHaveLength(1);
  expect(saved[0]).toMatchObject({ id: "kept", re: ID, device: MAC.id });
  expect(
    JSON.stringify({ ...(await page.evaluate(() => ({ ...localStorage }))) }),
  ).not.toContain("Got it");
  entry = recent.locator('[data-detail="kept"]');
  await entry.getByText("Details").click();
  await expect(
    entry.getByRole("textbox", { name: "Reply to MacBook" }),
  ).toBeVisible();
  await expect(
    entry.getByRole("list", { name: "Replies with MacBook" }),
  ).toHaveCount(0);
  expect(await noSideways(page)).toBe(false);
  expect(errors).toEqual([]);
});

test("no Reply field without a transfer id or a saved computer", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const entry = (id: string, over: object) => ({
    id,
    at: Date.now() - 60_000,
    sending: true,
    device: MAC.id,
    name: MAC.name,
    names: ["a.jpg"],
    count: 1,
    total: 5,
    state: "Complete",
    ...over,
  });
  const errors = await open(page, [
    entry("named", { re: ID }),
    entry("gone", { re: ID, device: "cd".repeat(32), name: "Old laptop" }),
    entry("plain", {}),
  ]);
  // A request from an engine that named no transfer has no Reply field.
  await push(page, {
    id: "in-2",
    state: "Request",
    from: MAC.id,
    files: [{ name: "q.txt", size: 3 }],
    total: 3,
  });
  await expect(page.getByRole("button", { name: "Accept" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: /^Reply to/ })).toHaveCount(0);

  const recent = page.getByRole("region", { name: "Recent" });
  await recent.locator('[data-detail="named"]').getByText("Details").click();
  await expect(
    recent.getByRole("textbox", { name: "Reply to MacBook" }),
  ).toBeVisible();
  // A removed computer, or an entry that names no transfer, has no fold.
  await expect(recent.locator('[data-detail="gone"]')).toHaveCount(0);
  await expect(recent.locator('[data-detail="plain"]')).toHaveCount(0);
  expect(errors).toEqual([]);
});
