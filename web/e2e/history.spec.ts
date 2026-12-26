// Offline checks of the phone's recent transfers and "Send again".
// mock-app.html runs the app's own Shell on a stand-in engine; the check pushes
// the end of each transfer in by hand. No socket opens and nothing is paired
// for real. This proves the list, what it stores and what "Send again" hands
// the engine, not a real repeated transfer.
import { expect, test, type Page } from "@playwright/test";
import {
  KEEP,
  NAMES,
  again,
  describe,
  load,
  presence,
  record,
  removed,
  summary,
  title,
  when,
  without,
  worth,
  type Past,
} from "../history.ts";
import { ending } from "../flow.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

// ── Rules, without a page ────────────────────────────────────────────────

test.describe("recent transfer rules", () => {
  const mac = { id: "mac", name: "MacBook" };
  const entry = (id: string, over: Partial<Past> = {}): Past => ({
    id,
    at: 1_000,
    sending: true,
    device: "mac",
    name: "MacBook",
    names: ["a.jpg"],
    count: 1,
    total: 5,
    state: "Complete",
    ...over,
  });

  test("only ended sends and arrived files are kept", () => {
    for (const state of ["Complete", "Failed", "Canceled", "Declined"])
      expect(worth({ state, sending: true })).toBe(true);
    expect(worth({ state: "Complete", sending: false })).toBe(true);
    for (const state of ["Declined", "Failed", "Canceled", "Request"])
      expect(worth({ state, sending: false })).toBe(false);
    for (const state of ["Preparing", "Sending", "Asking"])
      expect(worth({ state, sending: true })).toBe(false);
    expect(
      describe({ id: "x", state: "Sending", sending: true }, mac, ["a"], 1),
    ).toBeUndefined();
  });

  test("a description keeps names and sizes, never contents or the note", () => {
    const many = Array.from({ length: 30 }, (_, i) => `f${i}.jpg`);
    const p = describe(
      {
        id: "x",
        state: "Complete",
        sending: true,
        total: 99,
        // Whatever else a transfer carries is not copied.
        ...({ message: "secret note", files: [new Uint8Array(3)] } as object),
      },
      mac,
      many,
      42,
    )!;
    expect(p).toEqual({
      id: "x",
      at: 42,
      sending: true,
      device: "mac",
      name: "MacBook",
      names: many.slice(0, NAMES),
      count: 30,
      total: 99,
      state: "Complete",
    });
    expect(JSON.stringify(p)).not.toContain("secret");
    expect(title(p)).toBe("f0.jpg and 29 more");
    expect(title(entry("y"))).toBe("a.jpg");
  });

  test("newest first, no duplicates, capped", () => {
    let list: Past[] = [];
    for (let i = 0; i < KEEP + 5; i++) list = record(list, entry(`t${i}`));
    expect(list).toHaveLength(KEEP);
    expect(list[0].id).toBe(`t${KEEP + 4}`);
    list = record(list, entry("t10", { state: "Failed" }));
    expect(list.filter((p) => p.id === "t10")).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: "t10", state: "Failed" });
  });

  test("disconnecting a computer forgets its entries only", () => {
    const list = [entry("a"), entry("b", { device: "pc" }), entry("c")];
    expect(without(list, "mac").map((p) => p.id)).toEqual(["b"]);
  });

  test("presence names whether a saved computer can be reached", () => {
    const at = (s: string) => presence({ device: "mac" }, ["mac"], () => s);
    expect(at("Direct")).toEqual({ label: "Online", ok: true });
    expect(at("Relay")).toEqual({ label: "Online", ok: true });
    expect(at("Away")).toEqual({ label: "Offline", ok: false });
    expect(at("Looking")).toEqual({ label: "Checking…", ok: false });
    // A computer that was disconnected is not described at all.
    expect(presence({ device: "gone" }, ["mac"], () => "Direct")).toBeUndefined();
    expect(removed({ device: "gone" }, ["mac"])).toBe(true);
    expect(removed({ device: "mac" }, ["mac"])).toBe(false);
  });

  test("a damaged store loads what is sound", () => {
    expect(load(null)).toEqual([]);
    expect(load("x")).toEqual([]);
    expect(load({})).toEqual([]);
    const good = entry("ok");
    expect(
      load([
        good,
        { ...good }, // the same id twice
        null,
        { ...good, id: "" },
        { ...good, id: "n1", names: [] },
        { ...good, id: "n2", names: [3] },
        { ...good, id: "n3", count: 0 },
        { ...good, id: "n4", total: -1 },
        { ...good, id: "n5", at: Number.NaN },
        { ...good, id: "n6", state: "Request" },
        { ...good, id: "n7", sending: "yes" },
        { ...good, id: "n8", name: "x".repeat(51) },
        { ...good, id: "kept", extra: "dropped" },
      ]),
    ).toEqual([good, { ...good, id: "kept" }]);
    expect(
      load(Array.from({ length: KEEP + 3 }, (_, i) => entry(`e${i}`))),
    ).toHaveLength(KEEP);
  });

  test("send again repeats, asks for files, or offers nothing", () => {
    const yes = () => true;
    const no = () => false;
    expect(again(entry("a"), ["mac"], yes)).toBe("repeat");
    expect(again(entry("a"), ["mac"], no)).toBe("pick");
    expect(again(entry("a"), ["pc"], yes)).toBe("none");
    expect(again(entry("a", { sending: false }), ["mac"], yes)).toBe("none");
    // A failed or canceled send can be sent again too.
    expect(again(entry("a", { state: "Failed" }), ["mac"], no)).toBe("pick");
  });

  test("each ending reads plainly", () => {
    const at = "10:00";
    expect(summary(entry("a"), at)).toBe("Sent to MacBook · 10:00");
    expect(summary(entry("a", { state: "Failed" }), at)).toBe(
      "Did not reach MacBook · 10:00",
    );
    expect(summary(entry("a", { state: "Canceled" }), at)).toBe(
      "Canceled, to MacBook · 10:00",
    );
    expect(summary(entry("a", { state: "Declined" }), at)).toBe(
      "MacBook declined · 10:00",
    );
    expect(summary(entry("a", { sending: false }), at)).toBe(
      "From MacBook · 10:00",
    );
    const noon = new Date(2026, 5, 1, 12, 0).getTime();
    expect(when(noon, noon + 60_000, "en-GB")).toBe("12:00");
    expect(when(noon, noon + 3 * 86_400_000, "en-GB")).toBe("1 Jun");
  });
});

// ── The screen, on the stand-in engine ───────────────────────────────────

type Mock = {
  push(change: object): void;
  sent: string[];
  sends: { route: string; names: string[]; message: string }[];
};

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
  page.on("dialog", (d) => void d.accept());
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  return errors;
}
const mock = (page: Page) =>
  page.evaluate(() => {
    const m = (window as unknown as { __mock: Mock }).__mock;
    return { sent: [...m.sent], sends: [...m.sends] };
  });
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );
const stored = (page: Page) =>
  page.evaluate(() => JSON.parse(localStorage.getItem("bloop.history") ?? "[]"));

/** Sends a.jpg to the MacBook, ends it, and clears it off the live list. */
async function sendAndFinish(page: Page, ending = "Complete") {
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  await page.getByLabel("Message (optional)").fill("private words");
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  const id = (await mock(page)).sent.at(-1)!;
  await push(page, { id, state: ending, done: 5, total: 5 });
  // Still on the live list, so not listed twice.
  await expect(page.getByRole("region", { name: "Recent" })).toContainText(
    "Nothing sent or received yet.",
  );
  await expect(
    page.getByRole("button", { name: "Clear recent transfers" }),
  ).toHaveCount(0);
  await page.getByRole("button", { name: "Remove a.jpg from the list" }).click();
  return id;
}

for (const [label, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`a finished send is listed and sent again at ${label} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    const id = await sendAndFinish(page);

    const recent = page.getByRole("region", { name: "Recent" });
    await expect(recent).toBeVisible();
    await expect(recent.getByText("a.jpg")).toBeVisible();
    await expect(recent.getByText(/^Sent to MacBook · /)).toBeVisible();

    // The row says whether the computer can be reached. The stand-in engine
    // has no relay, so it is never online here; the word must still agree
    // with the Computers list, and stay inside the row.
    const here = recent.locator("[data-presence]");
    await expect(here).toHaveCount(1);
    await expect(here).toHaveText(/^(Offline|Checking…)$/);
    const computers = page.getByRole("region", { name: "Computers" });
    await expect
      .poll(async () => {
        const word = await here.getAttribute("data-presence");
        const text = (await computers.textContent()) ?? "";
        return word === "Offline"
          ? text.includes("Not found")
          : word === "Checking…"
            ? text.includes("Looking for it")
            : false;
      })
      .toBe(true);
    const box = (await here.boundingBox())!;
    expect(box.x + box.width).toBeLessThanOrEqual(width);

    // What is stored describes the send and nothing more.
    const saved = await stored(page);
    expect(saved).toHaveLength(1);
    expect(saved[0]).toMatchObject({
      id,
      sending: true,
      device: MAC.id,
      names: ["a.jpg"],
      state: "Complete",
    });
    expect(JSON.stringify(saved)).not.toContain("private words");

    // Same files, same computer, one tap.
    await recent
      .getByRole("button", { name: "Send a.jpg again to MacBook" })
      .click();
    const { sends } = await mock(page);
    expect(sends).toHaveLength(2);
    expect(sends[1]).toEqual({ route: MAC.route, names: ["a.jpg"], message: "" });
    await expect(
      page.getByRole("button", { name: /^Cancel a\.jpg/ }),
    ).toBeVisible();

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("after reopening, the list remains and asks for the files again", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await sendAndFinish(page, "Failed");
  await page.reload();
  await page.waitForFunction(
    () =>
      typeof (window as unknown as { __mock: Mock }).__mock.push === "function",
  );
  const recent = page.getByRole("region", { name: "Recent" });
  await expect(recent.getByText(/^Did not reach MacBook · /)).toBeVisible();
  // The picked files went with the visit: no silent send of nothing.
  await expect(
    recent.getByRole("button", { name: /^Send a\.jpg again/ }),
  ).toHaveCount(0);
  const [chooser] = await Promise.all([
    page.waitForEvent("filechooser"),
    recent
      .getByRole("button", { name: "Choose a.jpg again for MacBook" })
      .click(),
  ]);
  await chooser.setFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  // Chosen for that computer, so it goes straight there.
  await expect.poll(async () => (await mock(page)).sends.length).toBe(1);
  expect((await mock(page)).sends[0]).toMatchObject({
    route: MAC.route,
    names: ["a.jpg"],
  });
  expect(errors).toEqual([]);
});

test("arrived files are listed without a send again", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await push(page, {
    id: "in-1",
    state: "Complete",
    from: MAC.id,
    files: [{ name: "r.txt", size: 3 }],
    done: 3,
    total: 3,
  });
  await expect(page.getByText("From MacBook")).toBeVisible();
  // Removing unsaved files asks first; the in-page question is confirmed.
  await page.getByRole("button", { name: "Remove r.txt from the list" }).click();
  await page.getByRole("button", { name: "Confirm remove r.txt" }).click();
  const recent = page.getByRole("region", { name: "Recent" });
  await expect(recent.getByText(/^From MacBook · /)).toBeVisible();
  await expect(recent.getByRole("button", { name: /again/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a declined request leaves nothing in the list", async ({ page }) => {
  const errors = await open(page);
  await push(page, {
    id: "in-2",
    state: "Request",
    from: MAC.id,
    files: [{ name: "r.txt", size: 3 }],
    total: 3,
  });
  await push(page, { id: "in-2", state: "Declined" });
  await page.getByRole("button", { name: "Remove r.txt from the list" }).click();
  await expect(page.getByRole("region", { name: "Recent" })).toContainText(
    "Nothing sent or received yet.",
  );
  expect(await stored(page)).toEqual([]);
  expect(errors).toEqual([]);
});

test("an entry for a removed computer says so and offers no send again", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await page.addInitScript(() => {
    if (localStorage.getItem("bloop.history") === null)
      localStorage.setItem(
        "bloop.history",
        JSON.stringify([
          {
            id: "old-1",
            at: Date.now() - 60_000,
            sending: true,
            device: "cd".repeat(32),
            name: "Old laptop with a rather long name",
            names: ["holiday-photos-final-version-2.jpg"],
            count: 1,
            total: 5,
            state: "Complete",
          },
        ]),
      );
  });
  const errors = await open(page);
  const recent = page.getByRole("region", { name: "Recent" });
  await expect(recent.getByText("holiday-photos-final-version-2.jpg")).toBeVisible();
  await expect(recent.getByText("Computer removed")).toBeVisible();
  await expect(recent.locator("[data-presence]")).toHaveCount(1);
  await expect(recent.getByRole("button", { name: /again/ })).toHaveCount(0);
  expect(
    await page.evaluate(
      () => document.documentElement.scrollWidth > innerWidth,
    ),
  ).toBe(false);
  expect(errors).toEqual([]);
});

// A full store refuses writes; a blocked one refuses reads too. Only the
// history key is refused, so pairing data still loads. Sending and the list
// for this visit must carry on, without an error in the console or page.
for (const [label, blockReads] of [
  ["full", false],
  ["blocked", true],
] as const) {
  test(`a ${label} history store does not stop sending`, async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 812 });
    await page.addInitScript((reads) => {
      const set = Storage.prototype.setItem;
      const get = Storage.prototype.getItem;
      Storage.prototype.setItem = function (key: string, value: string) {
        if (key === "bloop.history")
          throw new DOMException("The quota has been exceeded.", "QuotaExceededError");
        return set.call(this, key, value);
      };
      if (reads)
        Storage.prototype.getItem = function (key: string) {
          if (key === "bloop.history")
            throw new DOMException("Access is denied.", "SecurityError");
          return get.call(this, key);
        };
    }, blockReads);
    const errors = await open(page);
    await sendAndFinish(page);

    // The entry shows for this visit although nothing could be stored.
    const recent = page.getByRole("region", { name: "Recent" });
    await expect(recent.getByText("a.jpg")).toBeVisible();
    await expect(recent.getByText(/^Sent to MacBook · /)).toBeVisible();
    expect(
      await page.evaluate(() => {
        try {
          return localStorage.getItem("bloop.history");
        } catch {
          return null;
        }
      }),
    ).toBeNull();

    // Sending again still reaches the engine.
    await recent
      .getByRole("button", { name: "Send a.jpg again to MacBook" })
      .click();
    expect((await mock(page)).sends).toHaveLength(2);
    expect(errors).toEqual([]);
  });
}

// The stand-in engine has no relay, so the computer reads as not reachable.
// "Send again" must still hand the send over, and when the engine reports that
// it did not get through, the person sees why and can retry; never silence.
test("send again to a computer that is away says so and can be retried", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await sendAndFinish(page);

  const recent = page.getByRole("region", { name: "Recent" });
  await expect(recent.locator("[data-presence]")).toHaveText(
    /^(Offline|Checking…)$/,
  );
  await recent
    .getByRole("button", { name: "Send a.jpg again to MacBook" })
    .click();
  expect((await mock(page)).sends).toHaveLength(2);
  const again = (await mock(page)).sent.at(-1)!;

  // The engine could not reach it.
  await push(page, {
    id: again,
    state: "Failed",
    error: "MacBook is not reachable. Open Bloop on it and try again.",
  });
  const row = page.locator("section.transfer", { hasText: "a.jpg" });
  await expect(row.getByRole("status")).toHaveText(
    "MacBook is not reachable. Open Bloop on it and try again.",
  );
  await expect(row.getByRole("button", { name: "Retry" })).toBeVisible();
  // Nothing on the screen still claims the send is under way.
  await expect(row.locator("progress")).toHaveCount(0);

  // Retry hands the same files to the same computer once more.
  await row.getByRole("button", { name: "Retry" }).click();
  await expect.poll(async () => (await mock(page)).sends.length).toBe(3);
  expect((await mock(page)).sends[2]).toEqual({
    route: MAC.route,
    names: ["a.jpg"],
    message: "",
  });

  expect(
    await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),
  ).toBe(false);
  expect(errors).toEqual([]);
});

test("Clear empties the list and the store", async ({ page }) => {
  const errors = await open(page);
  await sendAndFinish(page);
  await page.getByRole("button", { name: "Clear recent transfers" }).click();
  await expect(page.getByRole("region", { name: "Recent" })).toContainText(
    "Nothing sent or received yet.",
  );
  expect(await stored(page)).toEqual([]);
  expect(errors).toEqual([]);
});

test("disconnecting declines its requests and cancels its sends", () => {
  const to = (id: string) => ({ to: { id } });
  expect(
    ending(
      [
        { id: "r", state: "Request", sending: false, from: "mac" },
        { id: "m", state: "Receiving", sending: false, from: "mac" },
        { id: "s", state: "Sending", sending: true, again: to("mac") },
        { id: "d", state: "Complete", sending: false, from: "mac" },
        { id: "x", state: "Sending", sending: true, again: to("pc") },
        { id: "y", state: "Request", sending: false, from: "pc" },
      ],
      "mac",
    ),
  ).toEqual([
    { id: "r", do: "decline" },
    { id: "m", do: "cancel" },
    { id: "s", do: "cancel" },
  ]);
});

test("disconnecting answers a waiting request instead of leaving it", async ({
  page,
}) => {
  const errors = await open(page);
  await push(page, {
    id: "in-3",
    state: "Request",
    from: MAC.id,
    files: [{ name: "r.txt", size: 3 }],
    total: 3,
  });
  await expect(page.getByText("r.txt").first()).toBeVisible();
  await page
    .getByRole("button", { name: "Disconnect MacBook", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Confirm disconnect MacBook" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  const asked = await page.evaluate(
    () => (window as unknown as { __mock: { asked: string[] } }).__mock.asked,
  );
  expect(asked).toContain("decline:in-3");
  expect(errors).toEqual([]);
});

test("disconnecting a computer forgets its transfers", async ({ page }) => {
  const errors = await open(page);
  await sendAndFinish(page);
  await expect(page.getByRole("region", { name: "Recent" })).toBeVisible();
  await page
    .getByRole("button", { name: "Disconnect MacBook", exact: true })
    .click();
  await page
    .getByRole("button", { name: "Confirm disconnect MacBook" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  expect(await stored(page)).toEqual([]);
  expect(errors).toEqual([]);
});
