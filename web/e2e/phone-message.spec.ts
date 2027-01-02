// Bloop Message as someone uses it on the phone: the app's own screens and its
// own encrypted store, on a stand-in engine (mock-app.html). What the engine
// itself does is in phone-engine.spec.ts. Instead of a microphone there is a
// tone, which the browser records as Opus and plays for real. None of this
// proves an iPhone or a real microphone.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "Maya’s Mac", route: "r-maya" };
const PC = { id: "cd".repeat(32), name: "Office PC", route: "r-office" };
const ID = "c".repeat(64);
/* eslint-disable @typescript-eslint/no-explicit-any */

test.use({
  viewport: { width: 375, height: 812 },
  hasTouch: true,
  launchOptions: {
    args: ["--autoplay-policy=no-user-gesture-required"],
  },
});

type Options = { on?: boolean; friends?: string[]; there?: boolean };
async function open(
  page: Page,
  { on = true, friends = [MAC.id], there = false }: Options = {},
) {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.addInitScript(
    ({ devices, choice }) => {
      if (localStorage.getItem("bloop.devices") === null) {
        localStorage.setItem("bloop.devices", JSON.stringify(devices));
        if (choice)
          localStorage.setItem("bloop.message", JSON.stringify(choice));
      }
      class NoPeer extends EventTarget {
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
    { devices: [MAC, PC], choice: on && { on, with: friends } },
  );
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  await page.locator('[data-tab="messages"]').click();
  if (there) await reach(page);
  return errors;
}
const mock = <T, A = undefined>(
  page: Page,
  run: (m: any, a: A) => T | Promise<T>,
  arg?: A,
) =>
  page.evaluate(
    `(${run.toString()})(window.__mock, ${JSON.stringify(arg)})`,
  ) as Promise<T>;
/** The computers are there from now on, and the phone looks again. */
const reach = async (page: Page) => {
  await mock(page, (m) => {
    m.there = true;
    document.dispatchEvent(new Event("visibilitychange"));
  });
};
const arrive = (page: Page, what: object, bytes?: number[]) =>
  mock(page, (m, [what, bytes]) => m.arrive(what, bytes ?? undefined), [
    { device: MAC.id, ...what },
    bytes,
  ] as const);
const button = (page: Page, name = MAC.name) =>
  page.getByRole("button", { name: new RegExp(`^Messages with ${name}`) });
const box = (page: Page) =>
  page.getByRole("textbox", { name: `Message to ${MAC.name}` });
const log = (page: Page) => page.getByRole("log");
async function talk(page: Page) {
  await button(page).click();
  await expect(box(page)).toBeVisible();
}
/** What can be done with a message opens under it. */
async function more(page: Page, about: string, name: string) {
  await page.getByRole("button", { name: `More for: ${about}` }).click();
  await log(page).getByRole("button", { name, exact: true }).click();
}
async function say(page: Page, text: string) {
  await box(page).fill(text);
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(log(page).getByText(text, { exact: true })).toBeVisible();
}
const databases = (page: Page) =>
  page.evaluate(async () =>
    (await indexedDB.databases()).map((d) => d.name).sort(),
  );
const settings = async (page: Page) => {
  await page.locator('[data-tab="settings"]').click();
  return page.locator("main");
};

test("off, nothing of it runs; on, each device can be left out", async ({
  page,
}) => {
  const errors = await open(page, { on: false });
  const nothing = async () => {
    await expect(button(page)).toHaveCount(0);
    expect(await mock(page, (m) => !!m.talk)).toBe(false);
  };
  await nothing();
  expect(await databases(page)).toEqual([]);
  expect(await page.evaluate(() => Object.keys(localStorage))).not.toContain(
    "bloop.message",
  );
  // It says what it is for, and what to do at the other side.
  await expect(page.locator("main")).toContainText("turn it on there too");
  await page.getByRole("button", { name: "Turn on Messages" }).click();
  // Every device was connected with the person's own code, so all may write.
  await expect(button(page)).toHaveCount(1);
  await expect(button(page, PC.name)).toHaveCount(1);
  expect(await databases(page)).toEqual(["bloop-messages"]);

  let at = await settings(page);
  await expect(at.getByText(/iOS can clear them/)).toBeVisible();
  await expect(
    at.getByRole("switch", { name: "Show when a message waits" }),
  ).not.toBeChecked();
  await at.getByRole("switch", { name: `Messages with ${PC.name}` }).uncheck();
  await page.locator('[data-tab="messages"]').click();
  await expect(button(page)).toHaveCount(1);
  await expect(button(page, PC.name)).toHaveCount(0);

  // Off and on again: who was left out stays out, until allowed again.
  at = await settings(page);
  const main = at.getByRole("switch", { name: "Messages", exact: true });
  await main.click();
  await expect(main).not.toBeChecked();
  await expect(at.locator("[data-message-settings]")).toHaveCount(0);
  await nothing();
  await main.click();
  await expect(main).toBeChecked();
  await page.locator('[data-tab="messages"]').click();
  await expect(button(page, PC.name)).toHaveCount(0);
  await page
    .getByRole("button", { name: `Allow messages with ${PC.name}` })
    .click();
  await expect(button(page, PC.name)).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("it is not switched while a file waits for an answer", async ({
  page,
}) => {
  await open(page, { on: false });
  await mock(
    page,
    (m, from) =>
      m.push({
        id: "in-1",
        state: "Request",
        from,
        files: [{ name: "a", size: 1 }],
        total: 1,
      }),
    MAC.id,
  );
  const at = await settings(page);
  await at.getByRole("switch", { name: "Messages", exact: true }).click();
  await expect(at.getByRole("alert")).toHaveText(
    "Wait until no files are moving and no request is waiting, then try again.",
  );
  expect(await databases(page)).toEqual([]);
});

test("a message says it waits, and says delivered only once it was", async ({
  page,
}) => {
  const errors = await open(page);
  await talk(page);
  await say(page, "Lunch at one?");
  await expect(log(page)).toContainText(`Waiting for ${MAC.name}`);
  await expect(log(page)).not.toContainText("Delivered");
  await reach(page).catch(() => {});
  await expect(log(page)).toContainText("Delivered");
  await expect(log(page)).not.toContainText("Waiting");
  const id = await mock(page, (m) => m.taken[0].item.id);
  await mock(
    page,
    (m, a) => m.talk.store.commit(JSON.stringify({ do: "read", ...a })),
    { device: MAC.id, ids: [id] },
  );
  await expect(log(page)).toContainText("Read");
  expect(errors).toEqual([]);
});

for (const [why, words] of [
  ["refused", "hasn’t allowed messages from you"],
  ["too-old", "needs to update Bloop"],
])
  test(`a computer that is there but ${why} is not called away`, async ({
    page,
  }) => {
    await open(page);
    await mock(page, (m, why) => void (m.stuck = why), why);
    await reach(page);
    await talk(page);
    await say(page, "Hello");
    await expect(log(page)).toContainText(words);
  });

test("what nobody confirmed, or came too late, is said so and can go again", async ({
  page,
}) => {
  await open(page);
  await talk(page);
  await say(page, "Did it?");
  const mark = (state: string) =>
    mock(
      page,
      async (m, [device, state]) => {
        const { id } = m.talk.store.list(device).at(-1);
        await m.talk.store.commit(
          JSON.stringify({ do: "mark", device, id, state, why: "away" }),
        );
      },
      [MAC.id, state] as const,
    );
  await mark("noting");
  await mark("unsure");
  await expect(log(page)).toContainText("didn’t confirm it");
  await page.getByRole("button", { name: "Send again" }).click();
  await expect(log(page).getByText("Did it?", { exact: true })).toHaveCount(2);
  await mock(page, (m) => m.talk.store.expire(Date.now() + 31 * 24 * 3600e3));
  await expect(log(page)).toContainText("Not delivered.");
});

test("a message comes in, is counted, read, answered and found", async ({
  page,
}) => {
  const errors = await open(page, { there: true });
  await arrive(page, { text: "Café on Friday?" });
  await arrive(page, { text: "Bring the slides" });
  await expect(button(page)).toHaveAccessibleName(
    `Messages with ${MAC.name}, 2 new`,
  );
  await talk(page);
  // Both are new, and one line says where they begin.
  await expect(log(page).locator("li.fresh + li")).toContainText("Café");
  await more(page, "Café on Friday?", "Reply to: Café on Friday?");
  await expect(box(page)).toBeFocused();
  await say(page, "Yes");
  await expect(log(page).locator(".mine blockquote")).toContainText(
    "Café on Friday?",
  );
  expect(await mock(page, (m) => typeof m.taken[0].item.re)).toBe("string");

  const search = page.getByRole("searchbox");
  await search.fill("cafe");
  const results = page.getByRole("region", { name: "Search results" });
  await expect(results).toContainText("1 message");
  await search.fill("nothing like it");
  await expect(results).toContainText("Nothing found.");
  await search.fill("fri");
  await results.getByRole("button").click();
  await expect(page.locator("[data-seq]:focus")).toContainText("Café");

  await page.getByRole("button", { name: "Back" }).click();
  await expect(button(page)).toBeFocused();
  await expect(button(page)).toHaveAccessibleName(`Messages with ${MAC.name}`);
  expect(errors).toEqual([]);
});

test("messages are kept encrypted, and are there after a reload", async ({
  page,
}) => {
  await open(page);
  await talk(page);
  await say(page, "A very secret plan");
  await arrive(page, { text: "Another secret" });
  const kept = await page.evaluate(async () => {
    const db: IDBDatabase = await new Promise((ok) => {
      const r = indexedDB.open("bloop-messages");
      r.onsuccess = () => ok(r.result);
    });
    const all: unknown[] = [];
    for (const name of db.objectStoreNames)
      all.push(
        ...(await new Promise<unknown[]>((ok) => {
          const r = db.transaction(name).objectStore(name).getAll();
          r.onsuccess = () => ok(r.result);
        })),
      );
    db.close();
    const key = all.find((x) => x instanceof CryptoKey) as CryptoKey;
    const raw = all
      .filter((x) => !(x instanceof CryptoKey))
      .map((x: any) => new TextDecoder("latin1").decode(x.data))
      .join();
    return { raw, out: key.extractable, records: all.length };
  });
  expect(kept.records).toBe(3);
  expect(kept.out).toBe(false);
  expect(kept.raw).not.toMatch(/secret|device|text/);
  await page.reload();
  await page.locator('[data-tab="messages"]').click();
  await talk(page);
  await expect(log(page)).toContainText("A very secret plan");
  await expect(log(page)).toContainText("Another secret");
});

test("removing a computer takes its messages along, even with messages off", async ({
  page,
}) => {
  await open(page, { friends: [MAC.id, PC.id] });
  await talk(page);
  await say(page, "Goes away");
  await page.evaluate((pc) => {
    localStorage.setItem("bloop.devices", JSON.stringify([pc]));
  }, PC);
  await page.reload();
  await page.locator('[data-tab="messages"]').click();
  await expect(button(page, PC.name)).toBeVisible();
  await expect
    .poll(() => mock(page, (m) => [...m.talk.store.devices()]))
    .toEqual([]);
});

test("files go with their words once the computer was offered them", async ({
  page,
}) => {
  const errors = await open(page, { there: true });
  await talk(page);
  await page.getByLabel("Attach files").setInputFiles([
    {
      name: "plan.pdf",
      mimeType: "application/pdf",
      buffer: Buffer.from("abc"),
    },
  ]);
  await expect(page.getByRole("list", { name: "Files to send" })).toContainText(
    "plan.pdf",
  );
  await box(page).fill("The plan");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(page.getByText("plan.pdf")).toBeVisible();
  expect(await mock(page, (m) => m.sends[0])).toMatchObject({
    names: ["plan.pdf"],
    message: "The plan",
  });
  // Not offered yet, so no message names it.
  expect(await mock(page, (m) => m.taken.length)).toBe(0);
  await mock(
    page,
    (m, transfer) =>
      m.push({ id: m.sent[0], state: "Asking", error: "", transfer }),
    ID,
  );
  await expect
    .poll(() => mock(page, (m) => m.taken[0]?.item))
    .toMatchObject({
      kind: 1,
      text: "The plan",
      files: { transfer: ID, to: MAC.id, name: "plan.pdf", count: 1, total: 3 },
    });
  const mine = log(page).locator(".mine");
  await expect(mine).toHaveCount(1);
  await expect(mine).toContainText("The plan");
  await mock(page, (m) =>
    m.push({ id: m.sent[0], state: "Complete", done: 3 }),
  );
  await expect(mine).not.toContainText("Waiting");
  await page.reload();
  await page.locator('[data-tab="messages"]').click();
  await talk(page);
  await expect(log(page).locator(".mine")).toContainText("plan.pdf");
  await expect(log(page).locator(".mine")).toContainText("has it");
  expect(errors).toEqual([]);
});

test("files that come in are asked about inside their message", async ({
  page,
}) => {
  await open(page, { there: true });
  await mock(
    page,
    (m, [from, transfer]) =>
      m.push({
        id: "in-1",
        state: "Request",
        from,
        transfer,
        message: "Look",
        files: [{ name: "r.txt", size: 3 }],
        total: 3,
      }),
    [MAC.id, ID] as const,
  );
  await talk(page);
  // Before its message came the request is shown above, never missing.
  await expect(page.getByRole("button", { name: /^Accept/ })).toHaveCount(1);
  await arrive(page, {
    kind: 1,
    text: "Look",
    files: {
      transfer: ID,
      to: "ff".repeat(32),
      here: true,
      name: "r.txt",
      count: 1,
      total: 3,
    },
  });
  const theirs = log(page).locator("li").filter({ hasText: "r.txt" });
  await expect(page.getByText("Look", { exact: true })).toHaveCount(1);
  await theirs.getByRole("button", { name: /^Accept/ }).click();
  expect(await mock(page, (m) => m.asked)).toContain("accept:in-1:all");
});

/** A tone in place of a microphone, and whether it was let go. */
const tone = (page: Page) =>
  page.addInitScript(() => {
    const w = window as any;
    w.__mics = [];
    navigator.mediaDevices.getUserMedia = async () => {
      const c = new AudioContext();
      const o = c.createOscillator();
      const d = c.createMediaStreamDestination();
      o.connect(d);
      o.start();
      w.__mics.push(d.stream.getTracks()[0]);
      return d.stream;
    };
  });
const released = (page: Page) =>
  page.evaluate(() =>
    (window as any).__mics.every(
      (t: MediaStreamTrack) => t.readyState === "ended",
    ),
  );
const speak = (page: Page) =>
  page.getByRole("button", { name: "Record a voice note" });
test("a voice note goes out while it is spoken, and plays", async ({
  page,
}) => {
  await tone(page);
  const errors = await open(page, { there: true });
  await talk(page);
  await speak(page).click();
  await expect(
    page.getByText(`Goes to ${MAC.name} as you speak`),
  ).toBeVisible();
  // Pieces are there before it ended.
  await expect
    .poll(() => mock(page, (m) => m.taken.length), { timeout: 8000 })
    .toBeGreaterThan(1);
  await expect(
    page.getByRole("button", { name: "Stop", exact: true }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(log(page)).toContainText("Delivered");
  const pieces = await mock(page, (m) => m.taken.map((t: any) => t.item.voice));
  expect(pieces.map((p: any) => p.part)).toEqual(
    pieces.map((_: any, i: number) => i),
  );
  expect(pieces.filter((p: any) => p.last)).toHaveLength(1);
  expect(pieces.at(-1).last).toBe(true);
  await expect(log(page).locator(".mine")).toHaveCount(1);
  expect(await released(page)).toBe(true);

  await page.getByRole("button", { name: /^Play voice note/ }).click();
  await expect(
    page.getByRole("button", { name: "Pause voice note" }),
  ).toBeVisible();
  await expect
    .poll(() =>
      page
        .getByLabel("Played")
        .evaluate((e) => (e as HTMLProgressElement).value),
    )
    .toBeGreaterThan(0);
  // To its end, and back at the start.
  await expect(
    page.getByRole("button", { name: /^Play voice note/ }),
  ).toBeVisible({ timeout: 10_000 });
  expect(errors).toEqual([]);
});

test("away, a voice note waits until it ended, and can be deleted", async ({
  page,
}) => {
  await tone(page);
  await open(page);
  await talk(page);
  await speak(page).click();
  await expect(page.getByText("once you stop")).toBeVisible();
  await expect(page.getByText("0:01")).toBeVisible();
  await page.getByRole("button", { name: "Delete" }).click();
  await expect(speak(page)).toBeVisible();
  expect(await mock(page, (m, id) => m.talk.store.list(id), MAC.id)).toEqual(
    [],
  );
  await speak(page).click();
  await expect(page.getByText("0:01")).toBeVisible();
  await page.getByRole("button", { name: "Stop and send" }).click();
  await expect(log(page)).toContainText(`Waiting for ${MAC.name}`);
});

test("leaving the page ends a voice note and lets the microphone go", async ({
  page,
}) => {
  await tone(page);
  const errors = await open(page);
  await talk(page);
  await speak(page).click();
  await expect(page.getByText("0:01")).toBeVisible();
  await page.getByRole("button", { name: "Back" }).click();
  await expect.poll(() => released(page)).toBe(true);
  await talk(page);
  await expect(
    page.getByRole("button", { name: /^Play voice note/ }),
  ).toHaveCount(1);
  expect(errors).toEqual([]);
});

test("a microphone allowed after the page was left is let go at once", async ({
  page,
}) => {
  await tone(page);
  await open(page);
  await page.evaluate(() => {
    const w = window as any;
    const real = navigator.mediaDevices.getUserMedia;
    navigator.mediaDevices.getUserMedia = async (c) => {
      await new Promise((ok) => (w.__allow = ok));
      return real.call(navigator.mediaDevices, c);
    };
  });
  await talk(page);
  await speak(page).click();
  await page.waitForFunction("window.__allow");
  await page.getByRole("button", { name: "Back" }).click();
  await expect(button(page)).toBeVisible();
  await page.evaluate("window.__allow()");
  await page.waitForFunction("window.__mics.length === 1");
  await expect.poll(() => released(page), { timeout: 3000 }).toBe(true);
  expect(await mock(page, (m, id) => m.talk.store.list(id), MAC.id)).toEqual(
    [],
  );
});

test("without the microphone it says why, and writing still works", async ({
  page,
}) => {
  const errors = await open(page);
  await page.evaluate(() => {
    navigator.mediaDevices.getUserMedia = () =>
      Promise.reject(new DOMException("no", "NotAllowedError"));
  });
  await talk(page);
  await speak(page).click();
  await expect(page.getByRole("alert")).toHaveText(
    "Bloop can’t use the microphone. Allow it in your phone’s settings, or write instead.",
  );
  await say(page, "Written instead");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await page.evaluate(() => {
    (window as any).MediaRecorder = undefined;
  });
  await speak(page).click();
  await expect(page.getByRole("alert")).toContainText(
    "can’t record voice notes",
  );
  expect(errors).toEqual([]);
});

/** Stands in for the browser's notification service. */
const service = (page: Page, permission: string) =>
  page.addInitScript((permission) => {
    const w = window as any;
    let n = 0;
    let sub: any = null;
    w.__asked = 0;
    const pushManager = {
      getSubscription: async () => sub,
      subscribe: async (o: any) => {
        if (!o.userVisibleOnly || o.applicationServerKey.length !== 65)
          throw new Error("bad key");
        return (sub = {
          endpoint: `https://web.push.apple.com/${++n}`,
          unsubscribe: async () => {
            sub = null;
            return true;
          },
        });
      },
    };
    const reg = { pushManager };
    Object.defineProperty(navigator, "serviceWorker", {
      value: { ready: Promise.resolve(reg), getRegistration: async () => reg },
    });
    w.PushManager = class {};
    w.Notification = {
      requestPermission: async () => (w.__asked++, permission),
    };
    w.__sub = () => sub?.endpoint;
  }, permission);
const ring = (page: Page) =>
  page.getByRole("switch", { name: "Show when a message waits" });

test("ringing is off, asks only when turned on, and tells only friends", async ({
  page,
}) => {
  await service(page, "granted");
  await open(page, { there: true });
  await settings(page);
  await expect(ring(page)).not.toBeChecked();
  expect(await page.evaluate("window.__asked")).toBe(0);
  expect(await mock(page, (m) => m.woken)).toEqual([]);
  await ring(page).click();
  await expect(ring(page)).toBeChecked();
  await expect
    .poll(() => mock(page, (m) => m.woken))
    .toEqual([
      {
        route: MAC.route,
        endpoint: "https://web.push.apple.com/1",
        sizes: [65, 32],
      },
    ]);
  // A computer that may no longer write may no longer ring either.
  await page
    .getByRole("switch", { name: `Messages with ${MAC.name}` })
    .uncheck();
  await expect
    .poll(() => page.evaluate("window.__sub()"))
    .toBe("https://web.push.apple.com/2");
  await ring(page).click();
  await expect(ring(page)).not.toBeChecked();
  await expect.poll(() => page.evaluate("window.__sub()")).toBeUndefined();
});

test("a refused permission, or a computer that does not ring, is said plainly", async ({
  page,
}) => {
  await service(page, "denied");
  await open(page, { there: true });
  const at = await settings(page);
  await ring(page).click();
  await expect(at.getByRole("alert")).toContainText(
    "Notifications are off for Bloop.",
  );
  await expect(ring(page)).not.toBeChecked();
  await page.evaluate(() => {
    (window as any).Notification.requestPermission = async () => "granted";
  });
  await mock(page, (m) => void (m.rings = false));
  await ring(page).click();
  await expect(at.getByText(`${MAC.name} doesn’t do this.`)).toBeVisible();
});

for (const [scheme, width] of [
  ["light", 375],
  ["dark", 375],
  ["light", 320],
] as const)
  test(`${scheme} at ${width}: nothing runs off the side, and targets are large`, async ({
    page,
  }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width, height: 667 });
    await open(page);
    await arrive(page, { text: "W".repeat(300) });
    await arrive(
      page,
      {
        kind: 2,
        voice: { note: "1".repeat(32), part: 0, last: true, ms: 65_000 },
        id: "1".repeat(32),
      },
      [0x1a, 0x45, 0xdf, 0xa3],
    );
    await mock(
      page,
      (m, [from, transfer]) =>
        m.push({
          id: "in-1",
          state: "Request",
          from,
          transfer,
          files: [
            { name: "long-name-".repeat(20) + ".txt", size: 3 },
            { name: "b", size: 1 },
          ],
          total: 4,
        }),
      [MAC.id, ID] as const,
    );
    await arrive(page, {
      kind: 1,
      text: "",
      files: {
        transfer: ID,
        to: "ff".repeat(32),
        here: true,
        name: "long-name-".repeat(20) + ".txt",
        count: 2,
        total: 4,
      },
    });
    await talk(page);
    await page.getByRole("button", { name: /^More for: W/ }).click();
    await page.getByRole("button", { name: /^Reply to: W/ }).click();
    await say(page, "Fine");
    await page.getByRole("button", { name: /^More for: W/ }).click();
    const bad = await page.evaluate(() => {
      const wide = [
        document.documentElement,
        ...document.querySelectorAll("main, .log, .body"),
      ]
        .filter((e) => e.scrollWidth > e.clientWidth + 1)
        .map((e) => e.className || e.localName);
      const small = [
        ...document.querySelectorAll(
          "main button, main textarea, main input[type=search], .attach",
        ),
      ]
        .map((e) => ({ r: e.getBoundingClientRect(), e }))
        .filter(({ r }) => r.width && (r.width < 44 || r.height < 44))
        .map(({ e }) => e.getAttribute("aria-label") ?? e.textContent);
      return {
        wide,
        small,
        tall: document.documentElement.scrollHeight > innerHeight,
      };
    });
    expect(bad).toEqual({ wide: [], small: [], tall: false });
    await expect(page.getByRole("button", { name: "Back" })).toBeInViewport();
    await expect(box(page)).toBeInViewport();
    if (process.env.BLOOP_SHOTS)
      await page.screenshot({
        path: `${process.env.BLOOP_SHOTS}/${scheme}${width}.png`,
      });
    await page.getByRole("button", { name: "Back" }).click();
    const at = await settings(page);
    await expect(at.getByText(/iOS can clear them/)).toBeVisible();
    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    if (process.env.BLOOP_SHOTS)
      await page.screenshot({
        path: `${process.env.BLOOP_SHOTS}/${scheme}${width}-settings.png`,
        fullPage: true,
      });
  });

test("a message is reacted to, edited and deleted, there as well", async ({
  page,
}) => {
  const errors = await open(page, { there: true });
  await arrive(page, { id: "a1".repeat(16), text: "Dinner at eight?" });
  await talk(page);
  await more(page, "Dinner at eight?", "React with 👍");
  await expect(log(page).getByLabel("👍 from You")).toBeVisible();
  await say(page, "Yes, at eigth");
  await more(page, "Yes, at eigth", "Edit");
  const field = page.getByRole("textbox", { name: "Edit message" });
  await field.fill("Yes, at 8");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(log(page)).toContainText("Edited");
  const mine = log(page).locator("li.mine");
  await expect(mine).toContainText("Yes, at 8");
  const id = await mock(
    page,
    (m, id) => m.talk.store.list(id).at(-1).id,
    MAC.id,
  );
  const about = (change: object) => ({ kind: 3, re: id, change });
  await arrive(page, about({ do: "react", emoji: "🎉", on: true }));
  await expect(log(page).getByLabel(`🎉 from ${MAC.name}`)).toBeVisible();
  // They may not change what was written here, and theirs only theirs.
  await arrive(page, about({ do: "edit", text: "Forged" }));
  await arrive(page, about({ do: "delete" }));
  await expect(mine).toContainText("Yes, at 8");
  await expect(log(page)).not.toContainText("Forged");
  await arrive(page, {
    kind: 3,
    re: "a1".repeat(16),
    change: { do: "edit", text: "Dinner at nine?" },
  });
  await expect(log(page)).toContainText("Dinner at nine?");

  await more(page, "Yes, at 8", "Delete");
  await page.getByRole("button", { name: "Delete message" }).click();
  await expect(mine).toHaveText(/Message deleted$/);
  // None of it is a message by itself: not counted, not listed, not found.
  await expect(log(page).locator("li.said")).toHaveCount(2);
  const changes = await mock(page, (m) =>
    m.taken.flatMap((t: any) => t.item.change?.do ?? []),
  );
  expect(changes).toEqual(["react", "edit", "delete"]);
  await page.reload();
  await page.locator('[data-tab="messages"]').click();
  await expect(button(page)).toHaveAccessibleName(`Messages with ${MAC.name}`);
  await talk(page);
  await expect(log(page)).toContainText("Dinner at nine?");
  await expect(log(page)).toContainText("Message deleted");
  await expect(log(page)).not.toContainText("Yes, at 8");
  expect(errors).toEqual([]);
});

test("a change that comes before its message is not lost", async ({ page }) => {
  await open(page);
  const id = "b2".repeat(16);
  await arrive(page, { kind: 3, re: id, change: { do: "delete" } });
  await expect(button(page)).toHaveAccessibleName(`Messages with ${MAC.name}`);
  await arrive(page, { id, text: "Meant for somebody else" });
  await talk(page);
  await expect(log(page)).toContainText("Message deleted");
  await expect(page.locator("main")).not.toContainText("Meant for");
});

test("the conversation fits a small phone, with everything open", async ({
  page,
}) => {
  await page.setViewportSize({ width: 320, height: 640 });
  await open(page, { there: true });
  await arrive(page, {
    text:
      "Try this:\n```\nffmpeg -i a-very-long-name-that-does-not-fit.mov -c:v hevc_videotoolbox out.mp4\n```\nhttps://example.com/" +
      "long/".repeat(20),
  });
  await talk(page);
  await say(page, "W".repeat(120));
  await page.getByRole("button", { name: /^More for: W/ }).click();
  const wide = await page.evaluate(() =>
    [
      document.documentElement,
      ...document.querySelectorAll("main, .log, .body"),
    ]
      .filter((e) => e.scrollWidth > e.clientWidth + 1)
      .map((e) => e.className || e.localName),
  );
  expect(wide).toEqual([]);
  const small = await log(page)
    .locator(".tools button")
    .evaluateAll(
      (all) =>
        all
          .map((e) => e.getBoundingClientRect())
          .filter((r) => r.width < 48 || r.height < 48).length,
    );
  expect(small).toBe(0);
  for (const name of [/^Reply to: W/, "Delete"])
    await expect(log(page).getByRole("button", { name })).toBeInViewport();
  await page.screenshot({ path: "target/shots/phone-chat.png" });
});

/** A group that Maya's Mac made, with this phone and somebody unknown here. */
const ME = "11".repeat(32);
const LEE = "ef".repeat(32);
const trip = (page: Page) =>
  mock(
    page,
    (m, [mac, me, lee]) =>
      m.talk.store.commit(
        JSON.stringify({
          do: "join",
          group: "g:1",
          me,
          name: "Trip",
          people: [
            { name: "Maya", since: 1, devices: [mac] },
            { name: "Sam", since: 1, devices: [me] },
            { name: "Lee", since: 1, devices: [lee] },
          ],
          kept: { turn: 1, list: "", signature: "" },
        }),
      ),
    [MAC.id, ME, LEE],
  );

test("a group is read, written in and left on the phone", async ({ page }) => {
  const errors = await open(page);
  await trip(page);
  const row = page.getByRole("button", { name: "Group Trip, 1 new" });
  await expect(row).toContainText("Maya’s Mac added you to this group");
  await arrive(page, { group: "g:1", device: LEE, text: "Hi @Sam" });
  await page.getByRole("button", { name: "Group Trip, 2 new" }).click();
  await expect(log(page).locator("li.news")).toContainText("added you");
  const said = log(page).locator("li.said");
  await expect(said).toContainText("Lee");
  await expect(said).toHaveClass(/called/);
  // Only a computer can offer files to everybody.
  await expect(page.getByLabel("Attach files")).toBeHidden();
  await page.getByRole("textbox", { name: "Message to Trip" }).fill("Hello");
  await page.getByRole("button", { name: "Send", exact: true }).click();
  await expect(said.last()).toContainText(
    "Waiting for Maya’s Mac and Lee · Expires in 30 days",
  );
  await page.screenshot({ path: "target/shots/phone-group.png" });
  await page.getByRole("button", { name: "People in this group" }).click();
  const people = page.getByRole("region", { name: "People in Trip" });
  await expect(people.getByRole("listitem")).toHaveCount(3);
  await people.getByRole("button", { name: "Leave", exact: true }).click();
  await people.getByRole("button", { name: "Leave group" }).click();
  await expect(
    page.getByText("You are no longer in this group."),
  ).toBeVisible();
  await expect(
    page.getByRole("textbox", { name: "Message to Trip" }),
  ).toBeHidden();
  await people.getByRole("button", { name: "Delete this chat here" }).click();
  await expect(button(page)).toBeVisible();
  await expect(page.getByRole("button", { name: /^Group/ })).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("the voice room of a group is entered through a computer", async ({
  page,
}) => {
  await page.addInitScript(() =>
    localStorage.setItem("bloop.interact", '{"on":true}'),
  );
  const errors = await open(page);
  await trip(page);
  // A channel that leads nowhere, as much as a call asks of it.
  await page.evaluate(() => {
    const w = window as any;
    w.__mock.call.channel = true;
    const receiver = {
      track: new AudioContext()
        .createMediaStreamDestination()
        .stream.getTracks()[0],
    };
    Object.assign(RTCPeerConnection.prototype, {
      getTransceivers: () => [],
      addTransceiver: () => ({
        receiver,
        sender: { replaceTrack: async () => {} },
      }),
      createOffer: async () => ({ type: "offer", sdp: "v=0" }),
      async setLocalDescription(d: object) {
        Object.defineProperty(this, "localDescription", { value: d });
      },
      setRemoteDescription: async () => {},
      getStats: async () => new Map(),
    });
    navigator.mediaDevices.getUserMedia = async () =>
      new AudioContext().createMediaStreamDestination().stream;
  });
  await page.getByRole("button", { name: /^Group Trip/ }).click();
  const room = page.getByRole("region", { name: "Voice room" });
  await expect(room).toContainText("None is right now");
  await expect(room.getByRole("button")).toHaveCount(0);
  await mock(page, (m) => void (m.call.room = "g:1"));
  await expect(room).toContainText("through Maya’s Mac", { timeout: 15_000 });
  await page.screenshot({ path: "target/shots/phone-room-row.png" });
  await room.getByRole("button", { name: "Join" }).click();
  await expect(page.getByRole("heading", { name: "Trip" })).toBeVisible();
  await expect
    .poll(() => mock(page, (m) => m.asked))
    .toContain(`room:${MAC.route}:g:1`);
  const hear = (what: object) =>
    mock(page, (m, what) => m.call.hear(what), what);
  await hear({ say: "accepted" });
  await expect
    .poll(() => mock(page, (m) => m.call.said.map((s: any) => s.say)))
    .toContain("offer");
  await hear({ say: "answer", sdp: "v=0" });
  await hear({ say: "with", devices: [LEE] });
  await expect(page.getByRole("list", { name: "In the room" })).toHaveText(
    /You.*Maya’s Mac.*Lee/,
  );
  await page.screenshot({ path: "target/shots/phone-room.png" });
  // Files go to one person, not to a room.
  await expect(page.getByRole("button", { name: "Send files" })).toHaveCount(0);
  await page.getByRole("button", { name: "Leave" }).click();
  await expect(log(page)).toBeVisible();
  expect(errors).toEqual([]);
});

test("a long conversation is put together once, not for each letter typed", async ({
  page,
}) => {
  await open(page);
  await talk(page);
  await say(page, "First");
  const same = () =>
    mock(
      page,
      (m, id) => m.talk.store.list(id) === m.talk.store.list(id),
      MAC.id,
    );
  expect(await same()).toBe(true);
  // And it is never an old one.
  await arrive(page, { text: "Second", re: null });
  await expect(log(page).getByText("Second", { exact: true })).toBeVisible();
  await say(page, "Third");
  expect(
    await mock(
      page,
      (m, id) => m.talk.store.list(id).map((x: any) => x.text),
      MAC.id,
    ),
  ).toEqual(["First", "Second", "Third"]);
});
