// Offline checks for the installable phone app. Not part of `tsc -p web`
// (which reads only the top-level files); run by the Playwright harness against
// a mocked origin serving target/web-test. No relay, socket or real pairing is used.
import { expect, test } from "@playwright/test";
import {
  admit,
  admitReadable,
  asking,
  confirmRemove,
  deliver,
  label,
  left,
  merge,
  picked,
  retryable,
  safety,
  size,
  status,
  tap,
  tidy,
  waiting,
} from "../flow.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";

// The manual transfer harness must stay on Bloop's public API, so a refactor of
// the private connection fields cannot silently break it.
test("test.html uses only the public Bloop API", async () => {
  const { existsSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  // Works whether the runner starts in the repo root or in web/.
  const file = ["web/test.html", "test.html"]
    .map((p) => resolve(process.cwd(), p))
    .find((p) => existsSync(p));
  expect(file, "web/test.html not found").toBeTruthy();
  const html = readFileSync(file!, "utf8");
  expect(html).not.toMatch(/\.(lines|pc|channel|drop|engine)\b/);
  expect(html).toContain("b.cut(");
});

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`boots with no console errors at ${name} width`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    await page.setViewportSize({ width, height });
    await page.goto(ORIGIN);
    await expect(page.getByRole("heading")).toBeVisible();
    // Nothing may scroll sideways.
    const wide = await page.evaluate(
      () => document.documentElement.scrollWidth > innerWidth,
    );
    expect(wide).toBe(false);
    expect(errors).toEqual([]);
  });
}

// With nothing paired, the first screen is the pairing screen. Nothing here
// touches the network: Connect stays disabled until a code is typed.
test("pairing screen asks for a code and a name", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto(ORIGIN);
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  const connect = page.getByRole("button", { name: "Connect", exact: true });
  await expect(connect).toBeDisabled();
  await page.getByLabel("Code").fill("4821 violet lantern moss");
  await expect(connect).toBeEnabled();
  await page.getByLabel("Code").fill("   ");
  await expect(connect).toBeDisabled();
  await expect(page.getByLabel("This phone's name")).not.toHaveValue("");
  expect(errors).toEqual([]);
});

// The send screen's rules, checked without a browser page or a computer.
test.describe("send flow rules", () => {
  const mac = { id: "mac", name: "MacBook", route: "r1" };
  const pc = { id: "pc", name: "PC", route: "r2" };
  const saved = ["mac", "pc"];

  test("the safety ID is four groups of four, in capitals", () => {
    expect(safety("ab12cd34ef56ab78" + "00".repeat(24))).toBe(
      "AB12 CD34 EF56 AB78",
    );
    expect(safety("")).toBe("");
  });

  test("tapping a computer sends what is ready, else asks for files", () => {
    expect(tap(0)).toBe("pick");
    expect(tap(3)).toBe("send");
  });

  test("files picked after tapping a computer go straight to it", () => {
    expect(picked([], ["a.jpg", "b.jpg"], pc, saved)).toEqual({
      staged: [],
      send: { to: pc, files: ["a.jpg", "b.jpg"] },
    });
  });

  test("files picked from Choose or Add more join the list", () => {
    expect(picked(["a.jpg"], ["b.jpg"], undefined, saved)).toEqual({
      staged: ["a.jpg", "b.jpg"],
    });
  });

  test("a dismissed picker changes nothing and sends nothing", () => {
    expect(picked(["a.jpg"], [], mac, saved)).toEqual({ staged: ["a.jpg"] });
    expect(picked([], [], mac, saved)).toEqual({ staged: [] });
  });

  test("empty files are dropped and named; real files pass untouched", () => {
    const a = { name: "a.jpg", size: 5 };
    const e = { name: "e.jpg", size: 0 };
    expect(admit([a])).toEqual({ files: [a], notice: "" });
    expect(admit([])).toEqual({ files: [], notice: "" });
    expect(admit([e])).toEqual({
      files: [],
      notice: "e.jpg is empty, so it was left out.",
    });
    expect(admit([a, e, { name: "f.jpg", size: 0 }])).toEqual({
      files: [a],
      notice: "2 empty files were left out.",
    });
  });

  test("unreadable files are named and left out; the rest stay sendable", async () => {
    const mk = (name: string, size: number, ok: boolean) => ({
      name,
      size,
      slice: () => ({
        arrayBuffer: () =>
          ok ? Promise.resolve(new ArrayBuffer(1)) : Promise.reject(new Error("x")),
      }),
    });
    const a = mk("a.jpg", 5, true);
    const b = mk("b.mov", 9, false);
    const c = mk("c.jpg", 0, true);
    expect(await admitReadable([a])).toEqual({ files: [a], notice: "" });
    const one = await admitReadable([a, b]);
    expect(one.files).toEqual([a]);
    expect(one.notice).toBe("b.mov could not be read, so it was left out.");
    const both = await admitReadable([a, b, c, mk("d", 3, false)]);
    expect(both.files).toEqual([a]);
    expect(both.notice).toBe(
      "c.jpg is empty, so it was left out. 2 files could not be read and were left out.",
    );
  });

  test("a pasted code becomes one clean line without joining words", () => {
    expect(tidy("4821 violet lantern moss")).toBe("4821 violet lantern moss");
    expect(tidy("4821\nviolet\r\nlantern\tmoss\n")).toBe(
      "4821 violet lantern moss",
    );
    expect(tidy("  4821   violet\u00a0lantern \u200bmoss ")).toBe(
      "4821 violet lantern moss",
    );
    expect(tidy("4821, Violet")).toBe("4821, Violet");
    expect(tidy(" \n ")).toBe("");
  });

  test("a computer disconnected while picking is never sent to", () => {
    expect(picked([], ["a.jpg"], mac, ["pc"])).toEqual({
      staged: ["a.jpg"],
    });
  });

  test("only failed or canceled sends to a saved computer can be retried", () => {
    const again = { to: mac };
    expect(retryable({ state: "Failed", sending: true, again }, saved)).toBe(
      true,
    );
    expect(
      retryable({ state: "Canceled", sending: true, again }, saved),
    ).toBe(true);
    for (const state of ["Complete", "Declined", "Sending", "Asking"])
      expect(retryable({ state, sending: true, again }, saved)).toBe(false);
    expect(retryable({ state: "Failed", sending: false, again }, saved)).toBe(
      false,
    );
    expect(retryable({ state: "Failed", sending: true }, saved)).toBe(false);
    expect(retryable({ state: "Failed", sending: true, again }, ["pc"])).toBe(
      false,
    );
  });

  test("sizes and titles read plainly", () => {
    expect(size(10)).toBe("1 KB");
    expect(size(5_400_000)).toBe("5.4 MB");
    expect(size(250_000_000)).toBe("250 MB");
    expect(size(1_300_000_000)).toBe("1.3 GB");
    expect(label(["Note.txt"])).toBe("Note.txt");
    expect(label(["a.jpg", "b.jpg", "c.jpg"])).toBe("a.jpg and 2 more");
  });
});

// The receive screen's rules: what an engine change does to the list, what
// the request and rows say, and how Save behaves. No engine or page needed.
test.describe("receive flow rules", () => {
  type T = {
    id: string;
    state: string;
    title: string;
    sending: boolean;
    device: string;
    done?: number;
    total?: number;
    speed?: number;
    sample?: [number, number];
    files?: { name: string; size: number }[];
  };
  const base = { title: "a.jpg", sending: false, device: "MacBook" };
  const request = {
    id: "in-1",
    state: "Request",
    total: 2000,
    files: [{ name: "a.jpg", size: 2000 }],
  };

  test("a request arrives first in the list, and Accept moves it on", () => {
    const sent: T = { id: "out-1", state: "Complete", ...base, sending: true };
    let all = merge<T>([sent], request, 0, base);
    expect(all.map((t) => [t.id, t.state])).toEqual([
      ["in-1", "Request"],
      ["out-1", "Complete"],
    ]);
    all = merge<T>(all, { id: "in-1", state: "Receiving", done: 0 }, 10, base);
    expect(all).toHaveLength(2);
    expect(all[0]).toMatchObject({ state: "Receiving", files: request.files });
  });

  test("a withdrawn request disappears, and others stay", () => {
    const all = merge<T>([], request, 0, base);
    expect(merge<T>(all, { id: "in-1", state: "Withdrawn" }, 1, base)).toEqual(
      [],
    );
    expect(merge<T>(all, { id: "zz", state: "Withdrawn" }, 1, base)).toEqual(
      all,
    );
  });

  test("known details are never replaced by the defaults", () => {
    const all = merge<T>([], request, 0, { ...base, device: "Studio" });
    const next = merge<T>(all, { id: "in-1", state: "Complete" }, 1, {
      ...base,
      title: "Files",
      device: "your computer",
    });
    expect(next[0]).toMatchObject({ title: "a.jpg", device: "Studio" });
  });

  test("speed is measured over at least a second of one state", () => {
    let all = merge<T>([], { id: "x", state: "Receiving", done: 0 }, 0, base);
    all = merge<T>(all, { id: "x", state: "Receiving", done: 1e6 }, 500, base);
    expect(all[0].speed).toBeUndefined();
    all = merge<T>(all, { id: "x", state: "Receiving", done: 3e6 }, 1500, base);
    expect(all[0].speed).toBe(2e6);
    expect(all[0].sample).toEqual([1500, 3e6]);
  });

  test("the request names the computer and what it sends", () => {
    expect(asking("MacBook", [{ name: "a.jpg" }])).toBe(
      "MacBook wants to send a.jpg",
    );
    expect(asking("MacBook", [{ name: "a" }, { name: "b" }])).toBe(
      "MacBook wants to send 2 files",
    );
    expect(asking("MacBook")).toBe("MacBook wants to send 0 files");
  });

  test("rows say how a receive is going and how it ended", () => {
    const r = { sending: false, device: "MacBook" };
    expect(status({ ...r, state: "Receiving" })).toBe("Receiving");
    expect(
      status({
        ...r,
        state: "Receiving",
        direct: false,
        total: 100e6,
        done: 40e6,
        speed: 2e6,
      }),
    ).toBe("Receiving · slow connection · 30 s left");
    expect(status({ ...r, state: "Complete" })).toBe("From MacBook");
    expect(status({ ...r, state: "Declined" })).toBe("You declined");
    expect(status({ ...r, sending: true, state: "Declined" })).toBe(
      "MacBook declined",
    );
    expect(status({ ...r, state: "Failed" })).toBe("Did not work. Try again.");
    expect(status({ ...r, state: "Canceled", error: "MacBook canceled" })).toBe(
      "MacBook canceled",
    );
    expect(status({ ...r, state: "Unknown" })).toBe("");
  });

  test("time left reads in seconds, minutes or hours", () => {
    expect(left(100, 0)).toBe("");
    expect(left(100, 99, 1)).toBe("");
    expect(left(30, 0, 1)).toBe("30 s left");
    expect(left(600, 0, 1)).toBe("about 10 min left");
    expect(left(7200, 0, 1)).toBe("about 2 h left");
  });

  test("only finished receives offer Save, and removing them unsaved asks", () => {
    expect(waiting({ state: "Complete", sending: false })).toBe(true);
    expect(waiting({ state: "Complete", sending: true })).toBe(false);
    expect(waiting({ state: "Receiving", sending: false })).toBe(false);
    expect(confirmRemove({ state: "Complete", sending: false }, false)).toBe(
      true,
    );
    expect(confirmRemove({ state: "Complete", sending: false }, true)).toBe(
      false,
    );
    expect(confirmRemove({ state: "Failed", sending: false }, false)).toBe(
      false,
    );
    expect(confirmRemove({ state: "Complete", sending: true }, false)).toBe(
      false,
    );
  });

  test("Save uses the share sheet when it can, else one download each", async () => {
    const shared: string[][] = [];
    const downloaded: string[] = [];
    const share = async (f: string[]) => void shared.push(f);
    const download = (f: string) => void downloaded.push(f);
    expect(await deliver(["a", "b"], share, download)).toBe("shared");
    expect(shared).toEqual([["a", "b"]]);
    expect(downloaded).toEqual([]);
    expect(await deliver(["a", "b"], undefined, download)).toBe("downloaded");
    expect(downloaded).toEqual(["a", "b"]);
  });

  test("closing the share sheet is not an error; real failures are", async () => {
    const fail = (name: string) => async () => {
      throw Object.assign(new Error(name), { name });
    };
    const none = () => {
      throw new Error("must not download");
    };
    expect(await deliver(["a"], fail("AbortError"), none)).toBe("closed");
    await expect(deliver(["a"], fail("NotAllowedError"), none)).rejects.toThrow(
      "NotAllowedError",
    );
  });

  test("Save with nothing left on the phone says so and opens nothing", async () => {
    const never = async () => {
      throw new Error("must not share");
    };
    const none = () => {
      throw new Error("must not download");
    };
    expect(await deliver([], never, none)).toBe("gone");
  });
});

test("manifest is installable and the shell is standalone", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(ORIGIN);
  const href = await page
    .locator('link[rel="manifest"]')
    .getAttribute("href");
  const manifest = await (await page.request.get(new URL(href!, ORIGIN).href)).json();
  expect(manifest.display).toBe("standalone");
  expect(manifest.start_url).toBe("./");
  expect(manifest.scope).toBe("./");
  // An id resolves against the host, not the folder, so "./" would claim the
  // whole of a shared host. Left out, it is the start address.
  expect(manifest.id).toBeUndefined();
  const sizes = manifest.icons.map((i: { sizes: string }) => i.sizes);
  expect(sizes).toEqual(expect.arrayContaining(["192x192", "512x512"]));
  const maskable = manifest.icons.find(
    (i: { purpose?: string }) => i.purpose === "maskable",
  );
  expect(maskable, "maskable icon entry").toBeTruthy();
  const icon = await page.request.get(new URL(maskable.src, ORIGIN).href);
  expect(icon.ok()).toBe(true);
  expect(icon.headers()["content-type"]).toContain("image/svg+xml");
  expect(errors).toEqual([]);
});

test("service worker never takes over a running page", async ({ page }) => {
  const source = await (
    await page.request.get(new URL("sw.js", ORIGIN).href)
  ).text();
  expect(source).not.toMatch(/skipWaiting|clients\.claim/);
});

test("page code never reloads or navigates itself on a service worker update", async () => {
  const { readdirSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  const dir = [resolve(process.cwd(), "web"), process.cwd()].find((d) =>
    readdirSync(d).includes("boot.tsx"),
  );
  expect(dir, "web/ sources not found").toBeTruthy();
  const files = readdirSync(dir!).filter((f) => /\.(tsx?|js)$/.test(f));
  expect(files).toContain("boot.tsx");
  for (const f of files) {
    const text = readFileSync(resolve(dir!, f), "utf8");
    expect(text, f).not.toMatch(
      /controllerchange|updatefound|location\.reload|location\.replace|\.skipWaiting|postMessage\(\s*["']SKIP/,
    );
  }
});

test("service worker never forces an update, so a new version waits for the next launch", async ({
  page,
}) => {
  const source = await (
    await page.request.get(new URL("sw.js", ORIGIN).href)
  ).text();
  type Ev = {
    request: { url: string; method: string; mode: string };
    respondWith?: (p: Promise<unknown>) => void;
  };
  const heard: string[] = [];
  const handlers: Record<string, (e: Ev) => void> = {};
  const store = new Map<string, unknown>();
  const scope = "https://bloop.test/app/";
  const reply = (body: string) => ({
    ok: true,
    clone() {
      return this;
    },
    text: async () => body,
    body,
  });
  const cache = {
    match: async (r: { url: string }) => store.get(r.url),
    put: async (r: { url: string }, a: unknown) => void store.set(r.url, a),
    keys: async () => [...store.keys()].map((url) => ({ url })),
    delete: async (r: { url: string }) => store.delete(r.url),
  };
  let network = 0;
  const opened: string[] = [];
  const caches = {
    open: async (name: string) => {
      opened.push(name);
      return cache;
    },
    // Looks through every project's caches on a shared host: never ours to use.
    match: async () => reply("another project's file"),
  };
  const asked: RequestInit[] = [];
  const net = async (_: unknown, options?: RequestInit) => {
    network++;
    if (options) asked.push(options);
    return reply("from network");
  };
  new Function("self", "registration", "caches", "fetch", source)(
    {
      addEventListener: (name: string, fn: (e: Ev) => void) => {
        heard.push(name);
        handlers[name] = fn;
      },
    },
    { scope },
    caches,
    net,
  );
  // No install, activate or message handler: nothing can force an early takeover.
  expect(heard).toEqual(["fetch", "push", "notificationclick"]);

  const ask = async (url: string, method = "GET", mode = "cors") => {
    let answer: Promise<unknown> | undefined;
    handlers.fetch({
      request: { url, method, mode },
      respondWith: (p) => {
        answer = p;
      },
    });
    return answer && ((await answer) as { body: string });
  };

  // Not ours: uploads, other sites and anything outside the app's scope.
  expect(await ask(scope + "send", "POST")).toBeUndefined();
  expect(await ask("https://other.test/app/x.js")).toBeUndefined();
  expect(await ask("https://bloop.test/elsewhere/x.js")).toBeUndefined();
  expect(store.size).toBe(0);

  // A named build is fetched once and then served from the cache.
  const asset = scope + "assets/index-abc123.js";
  expect((await ask(asset))?.body).toBe("from network");
  expect((await ask(asset))?.body).toBe("from network");
  expect(network).toBe(1);

  // The page is rechecked each time, and the kept copy is the fallback offline.
  const page1 = scope;
  await ask(page1, "GET", "navigate");
  await ask(page1, "GET", "navigate");
  expect(network).toBe(3);
  // The host may let the browser reuse a page for minutes; a new version must
  // not wait for that. Links with a query are the same page, kept once.
  expect(asked).toHaveLength(2);
  expect(asked[0].cache).toBe("no-cache");
  await ask(page1 + "?from=qr", "GET", "navigate");
  expect([...store.keys()].filter((k) => !k.includes("/assets/"))).toEqual([
    page1,
  ]);
  expect(new Set(opened).size).toBe(1);
  expect(opened[0]).toMatch(/^bloop-/);
  store.set(page1, reply("kept page"));
  const offline = new Function("self", "registration", "caches", "fetch", source);
  offline(
    {
      addEventListener: (name: string, fn: (e: Ev) => void) => {
        handlers[name] = fn;
      },
    },
    { scope },
    caches,
    async () => {
      throw new Error("offline");
    },
  );
  expect((await ask(page1, "GET", "navigate"))?.body).toBe("kept page");

  // A server error does not replace a kept copy, and is not stored.
  const failing = new Function("self", "registration", "caches", "fetch", source);
  failing(
    {
      addEventListener: (name: string, fn: (e: Ev) => void) => {
        handlers[name] = fn;
      },
    },
    { scope },
    caches,
    async () => ({ ok: false, body: "server error", clone: () => ({}) }),
  );
  expect((await ask(page1, "GET", "navigate"))?.body).toBe("kept page");
  expect(store.get(page1)).toMatchObject({ body: "kept page" });
  // With nothing kept, the error is passed on as it is.
  store.delete(page1);
  expect((await ask(page1, "GET", "navigate"))?.body).toBe("server error");
});

test("no wake lock is taken and no cue shows while nothing is paired", async ({
  page,
}) => {
  // The engine looks up relays over the network at boot. Cut every request to
  // another origin off as if offline, so the run never depends on the test
  // machine's network, and accept only that failure for those origins.
  const app = new URL(ORIGIN).origin;
  const blocked = new Set<string>();
  await page.route(
    (url) => /^(https?|wss?):$/.test(url.protocol) && url.origin !== app,
    (route) => {
      blocked.add(new URL(route.request().url()).origin);
      return route.abort("internetdisconnected");
    },
  );
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const text = m.text();
    let from = "";
    try {
      from = new URL(m.location().url).origin;
    } catch {
      // No address: not one of ours, so it counts.
    }
    if (
      text.includes("net::ERR_INTERNET_DISCONNECTED") &&
      from !== app &&
      blocked.has(from)
    )
      return;
    errors.push(text);
  });
  await page.addInitScript(() => {
    const w = window as unknown as { __locks: { open: number; asked: number } };
    w.__locks = { open: 0, asked: 0 };
    Object.defineProperty(navigator, "wakeLock", {
      value: {
        request: async () => {
          w.__locks.asked++;
          w.__locks.open++;
          const target = new EventTarget();
          return Object.assign(target, {
            released: false,
            type: "screen",
            release: async () => {
              w.__locks.open--;
              target.dispatchEvent(new Event("release"));
            },
          });
        },
      },
    });
  });
  await page.goto(ORIGIN);
  // Driving a real transfer needs a paired computer, which this offline run
  // does not have. With none paired the cue and the lock must stay absent.
  await page.waitForTimeout(500);
  const locks = await page.evaluate(
    () => (window as unknown as { __locks: { open: number } }).__locks,
  );
  expect(locks.open).toBe(0);
  await expect(page.locator(".hint")).toHaveCount(0);
  expect(errors).toEqual([]);
});

test("a notice says the same words whatever is sent, and opens only Bloop", async ({
  page,
}) => {
  const source = await (
    await page.request.get(new URL("sw.js", ORIGIN).href)
  ).text();
  const scope = "https://host.test/bloop/";
  const shown: unknown[] = [];
  const did: string[] = [];
  let windows: { url: string; focus(): void }[] = [];
  const handlers: Record<string, (e: object) => void> = {};
  new Function("self", "registration", "clients", source)(
    { addEventListener: (n: string, f: () => void) => (handlers[n] = f) },
    { scope, showNotification: async (...a: unknown[]) => shown.push(a) },
    {
      matchAll: async () => windows,
      openWindow: async (url: string) => did.push(`open ${url}`),
    },
  );
  const fire = async (name: string, more: object) => {
    let all: Promise<unknown> | undefined;
    handlers[name]({ waitUntil: (p: Promise<unknown>) => (all = p), ...more });
    await all;
  };
  await fire("push", { data: null });
  await fire("push", { data: { text: () => "Maya: a secret", json: () => ({}) } });
  expect(shown).toHaveLength(2);
  expect(shown[1]).toEqual(shown[0]);
  expect(shown[0]).toEqual([
    "Bloop",
    {
      body: "Something is waiting for you. Open Bloop to get it.",
      tag: "bloop",
      icon: "icon-192.png",
    },
  ]);
  const click = () => fire("notificationclick", { notification: { close() {} } });
  // Another project at the same host is not Bloop.
  const other = { url: "https://host.test/other/", focus: () => did.push("other") };
  windows = [other];
  await click();
  windows = [other, { url: scope, focus: () => did.push("focus") }];
  await click();
  expect(did).toEqual([`open ${scope}`, "focus"]);
});
