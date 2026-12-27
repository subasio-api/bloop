// The published phone app, exactly as scripts/build-web.sh left it in web/dist,
// at its real address. The browser is told that subasio-api.github.io is this
// computer, and that no other host exists, so nothing leaves it. The stand-in
// host behaves like GitHub Pages: plain files, no headers of ours, no rewrites,
// ten minutes of browser caching, and nothing outside /bloop/.
import { expect, test as base, type BrowserContext, type Page } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { createServer, type Server } from "node:https";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { extname, join } from "node:path";
import { chromium } from "@playwright/test";

const HOST = "https://subasio-api.github.io";
const APP = `${HOST}/bloop/`;
const DIST = process.env.BLOOP_WEB_DIST ?? "web/dist";
const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json; charset=utf-8",
};

/** Every published file by its path under /bloop/. */
function published() {
  const files = new Map<string, Buffer>();
  for (const e of readdirSync(DIST, { recursive: true, withFileTypes: true }))
    if (e.isFile()) {
      const path = join(e.parentPath, e.name);
      files.set(path.slice(join(DIST, "/").length).replaceAll("\\", "/"), readFileSync(path));
    }
  return files;
}
type Host = {
  files: Map<string, Buffer>;
  asked: { path: string; status: number }[];
  down: boolean;
};
const test = base.extend<{ host: Host; phone: BrowserContext; tab: Page }>({
  host: async ({}, use) => {
    const dir = mkdtempSync(join(tmpdir(), "bloop-pages-"));
    execFileSync(
      "openssl",
      ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
        "-subj", "/CN=subasio-api.github.io",
        "-keyout", join(dir, "key.pem"), "-out", join(dir, "cert.pem")],
      { stdio: "ignore" },
    );
    const host: Host = { files: published(), asked: [], down: false };
    const server: Server = createServer(
      { key: readFileSync(join(dir, "key.pem")), cert: readFileSync(join(dir, "cert.pem")) },
      (req, res) => {
        if (host.down) return void req.socket.destroy();
        const path = new URL(req.url!, HOST).pathname;
        const answer = (status: number, type: string, body: Buffer | string, more = {}) => {
          host.asked.push({ path, status });
          res.writeHead(status, { "content-type": type, "cache-control": "max-age=600", ...more });
          res.end(body);
        };
        if (path === "/bloop")
          return answer(301, "text/html", "", { location: APP });
        const name = path.startsWith("/bloop/")
          ? path.slice("/bloop/".length) || "index.html"
          : undefined;
        const body = name === undefined ? undefined : host.files.get(name);
        if (!body) return answer(404, "text/html", "Not found");
        answer(200, TYPES[extname(name!)] ?? "application/octet-stream", body);
      },
    );
    await new Promise<void>((ok) => server.listen(0, "127.0.0.1", ok));
    process.env.BLOOP_PAGES_PORT = String((server.address() as AddressInfo).port);
    await use(host);
    server.closeAllConnections();
    await new Promise((ok) => server.close(ok));
    rmSync(dir, { recursive: true });
  },
  phone: async ({ host: _ }, use) => {
    const browser = await chromium.launch({
      args: [
        `--host-resolver-rules=MAP subasio-api.github.io:443 127.0.0.1:${process.env.BLOOP_PAGES_PORT}, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1`,
        "--ignore-certificate-errors",
      ],
    });
    const context = await browser.newContext({ viewport: { width: 375, height: 812 } });
    await use(context);
    await browser.close();
  },
  tab: async ({ phone }, use) => use(await phone.newPage()),
});

/** Whatever goes wrong with the site itself. The engine also looks for relays
    on other hosts, which do not exist here, and only that may fail. */
function problems(page: Page) {
  const all: string[] = [];
  page.on("pageerror", (e) => all.push(e.message));
  page.on("console", (m) => {
    if (m.type() !== "error") return;
    const from = m.location().url;
    const elsewhere = /^(https|wss):/.test(from) && !from.startsWith(HOST);
    const relay = /WebSocket connection to 'wss:/.test(m.text());
    if (!((elsewhere || relay) && /ERR_(NAME_NOT_RESOLVED|INTERNET_DISCONNECTED)/.test(m.text())))
      all.push(`${m.text()} (${from})`);
  });
  return all;
}
const ready = (page: Page) =>
  expect(page.getByRole("heading", { name: "Connect your computer" })).toBeVisible();

test("starts under /bloop/ with every file found and nothing outside it", async ({
  host,
  tab,
}) => {
  const bad = problems(tab);
  const wasm = tab.waitForResponse((r) => r.url().endsWith(".wasm"));
  await tab.goto(APP);
  const engine = await wasm;
  expect(engine.status()).toBe(200);
  expect(engine.url()).toMatch(/^https:\/\/subasio-api\.github\.io\/bloop\/assets\//);
  await ready(tab);
  // The engine really ran: it made this phone's identity.
  expect(
    await tab.evaluate(() => JSON.parse(localStorage.getItem("bloop.identity")!).length),
  ).toBe(32);
  expect(
    await tab.evaluate(() => Object.keys(localStorage).filter((k) => !k.startsWith("bloop."))),
  ).toEqual([]);
  // The storage worker loads from the same folder and can write.
  const worker = [...host.files.keys()].find((f) => /assets\/store\.worker/.test(f));
  expect(worker).toBeTruthy();
  expect(
    await tab.evaluate(
      (url) =>
        new Promise((ok) => {
          const w = new Worker(url, { type: "module" });
          w.onerror = () => ok("did not start");
          w.onmessage = ({ data }) => ok(data.error ?? "wrote");
          w.postMessage({ call: 1, do: "open", key: "check-0" });
        }),
      APP + worker,
    ),
  ).toBe("wrote");
  expect(await tab.evaluate(() => crossOriginIsolated)).toBe(false);
  expect(host.asked.filter((a) => a.status !== 200)).toEqual([]);
  expect(host.asked.filter((a) => !a.path.startsWith("/bloop/"))).toEqual([]);
  expect(bad).toEqual([]);
});

test("installs as its own app, scoped to /bloop/", async ({ host, phone, tab }) => {
  const bad = problems(tab);
  await tab.goto(APP);
  await ready(tab);
  const scope = await tab.evaluate(async () => {
    const r = await navigator.serviceWorker.ready;
    return [r.scope, r.active!.scriptURL];
  });
  expect(scope).toEqual([APP, `${APP}sw.js`]);
  const cdp = await phone.newCDPSession(tab);
  const manifest = await cdp.send("Page.getAppManifest");
  expect(manifest.url).toBe(`${APP}manifest.webmanifest`);
  expect(manifest.errors).toEqual([]);
  const { id, icons, start_url, scope: within } = JSON.parse(manifest.data!);
  // The installed app's id. It resolves against the host, not the folder, and
  // is the start address when left out: on a shared host it must be ours alone.
  expect(id === undefined ? APP : new URL(id, HOST).href).toBe(APP);
  expect(new URL(start_url, manifest.url).href).toBe(APP);
  expect(new URL(within, manifest.url).href).toBe(APP);
  for (const { src } of icons)
    expect((await tab.request.fetch(
      `https://127.0.0.1:${process.env.BLOOP_PAGES_PORT}/bloop/${src}`,
      { ignoreHTTPSErrors: true },
    )).status(), src).toBe(200);
  expect(host.asked.filter((a) => a.status !== 200)).toEqual([]);
  expect(bad).toEqual([]);
});

test("the address in the QR code opens the app however it is written", async ({
  host,
  tab,
}) => {
  const bad = problems(tab);
  for (const [given, lands] of [
    [APP, APP],
    [`${HOST}/bloop`, APP],
    [`${APP}?from=qr`, `${APP}?from=qr`],
    [`${APP}#from-qr`, `${APP}#from-qr`],
    [`${APP}index.html`, `${APP}index.html`],
  ]) {
    await tab.goto(given);
    await ready(tab);
    expect(tab.url()).toBe(lands);
    // A hash alone does not load the page again, so leave in between.
    await tab.goto("about:blank");
  }
  expect(host.asked.filter((a) => a.status >= 400)).toEqual([]);
  expect(bad).toEqual([]);
});

test("a new version shows on the next launch, and opens offline", async ({
  host,
  phone,
  tab,
}) => {
  await tab.goto(APP);
  await ready(tab);
  await tab.evaluate(() => navigator.serviceWorker.ready.then(() => {}));
  // The second launch goes through the service worker and keeps every file.
  await tab.reload();
  await ready(tab);
  const kept = () =>
    tab.evaluate(async () => {
      const names = await caches.keys();
      const cache = await caches.open(names[0]);
      return { names, files: (await cache.keys()).map((r) => r.url) };
    });
  const before = await kept();
  expect(before.names).toHaveLength(1);
  expect(before.names[0]).toMatch(/^bloop-/);

  // Publish a version whose script has a new name; the old one is gone.
  const page = host.files.get("index.html")!.toString();
  const old = page.match(/assets\/index-[\w-]+\.js/)![0];
  const next = "assets/index-NEXT0000.js";
  host.files.set("index.html", Buffer.from(page.replace(old, next)));
  host.files.set(next, host.files.get(old)!);
  host.files.delete(old);
  const second = await phone.newPage();
  await tab.close();
  await second.goto(APP);
  await ready(second);
  expect(await second.locator("script[src]").getAttribute("src")).toContain(next);

  // The host is gone: the kept copy of the new version opens.
  host.down = true;
  await second.reload();
  await ready(second);
  expect(await second.locator("script[src]").getAttribute("src")).toContain(next);
});

/** Every relay address the page asks. No such host exists here, so the timing
    question a phone picks its relay by is answered in the relay's place. */
async function relays(page: Page) {
  const seen = new Set<string>();
  await page.context().route(
    (url) => url.pathname.endsWith("/ping"),
    (route) => {
      seen.add(route.request().url());
      return route.fulfill({ headers: { "access-control-allow-origin": "*" } });
    },
  );
  // Playwright's own event for sockets waits for a host that exists.
  const cdp = await page.context().newCDPSession(page);
  cdp.on("Network.webSocketCreated", (w) => seen.add(w.url.split("?")[0]));
  await cdp.send("Network.enable");
  return seen;
}
const sockets = (seen: Set<string>) => [...seen].filter((u) => u.startsWith("wss:")).sort();
const dotted = (seen: Set<string>) =>
  [...seen].filter((u) => new URL(u).hostname.endsWith("."));

// Safari refuses the certificate of a name written with its final dot, which
// is how the relays are listed. Chromium accepts it, so look at the address.
test("relays are opened by names an iPhone accepts", async ({ tab }) => {
  const seen = await relays(tab);
  await tab.goto(APP);
  await ready(tab);
  await expect.poll(() => sockets(seen).length, { timeout: 15_000 }).toBe(1);
  // Connecting asks every public relay for the computer.
  await tab.getByLabel("Code").fill("4821 violet lantern moss");
  await tab.getByRole("button", { name: "Connect", exact: true }).click();
  await expect.poll(() => sockets(seen).length, { timeout: 15_000 }).toBeGreaterThan(3);
  expect(dotted(seen)).toEqual([]);
  expect(sockets(seen)).toContain("wss://use1-1.relay.n0.iroh.link/relay");
});

test("a personal relay keeps its port and path", async ({ phone, tab }) => {
  await phone.addInitScript(() =>
    localStorage.setItem("bloop.relay", JSON.stringify("https://relay.example.org.:8443/base")),
  );
  const seen = await relays(tab);
  await tab.goto(APP);
  await expect.poll(() => sockets(seen).length, { timeout: 15_000 }).toBeGreaterThan(0);
  expect(sockets(seen)).toEqual(["wss://relay.example.org:8443/base/relay"]);
  expect(dotted(seen)).toEqual([]);
});

test("messages work under /bloop/, and keep to their own name on the shared host", async ({
  host,
  phone,
  tab,
}) => {
  await phone.addInitScript((id) => {
    if (localStorage.getItem("bloop.devices")) return;
    localStorage.setItem(
      "bloop.devices",
      JSON.stringify([{ id, name: "Maya’s Mac", route: id }]),
    );
  }, "ab".repeat(32));
  const bad = problems(tab);
  await tab.goto(APP);
  await expect(tab.getByRole("heading", { name: "Bloop", exact: true })).toBeVisible();
  const kept = () =>
    tab.evaluate(async () => (await indexedDB.databases()).map((d) => d.name));
  // Off, and nothing of it is there.
  expect(await kept()).toEqual([]);
  await expect(tab.getByRole("button", { name: /^Messages with/ })).toHaveCount(0);
  await tab.locator("[data-message-settings] summary").click();
  await tab.getByRole("switch", { name: "Bloop Message" }).click();
  // The real engine started again with messages.
  await expect(tab.getByRole("switch", { name: "Bloop Message" })).toBeChecked({
    timeout: 15_000,
  });
  await tab.getByRole("checkbox", { name: "Maya’s Mac" }).check();
  await tab.getByRole("button", { name: /^Messages with/ }).click();
  await tab.getByRole("textbox", { name: "Message to Maya’s Mac" }).fill("Hello");
  await tab.getByRole("button", { name: "Send", exact: true }).click();
  await expect(tab.getByRole("log")).toContainText("Waiting for Maya’s Mac");
  expect(await kept()).toEqual(["bloop-messages"]);
  expect(
    await tab.evaluate(() => Object.keys(localStorage).filter((k) => !k.startsWith("bloop."))),
  ).toEqual([]);
  // The next launch, with the messages it was left with.
  await tab.reload();
  await tab.getByRole("button", { name: /^Messages with/ }).click();
  await expect(tab.getByRole("log")).toContainText("Hello");
  expect(host.asked.filter((a) => a.status !== 200)).toEqual([]);
  expect(bad).toEqual([]);
});

test("nothing but the app is published", () => {
  expect(existsSync(DIST)).toBe(true);
  const names = [...published().keys()].sort();
  expect(names.filter((n) => n.endsWith(".html"))).toEqual(["index.html"]);
  for (const n of names)
    expect(n).toMatch(
      /^(index\.html|sw\.js|manifest\.webmanifest|icon-(180|192|512)\.png|icon-maskable\.svg|assets\/(index-[\w-]+\.(js|css)|store\.worker-[\w-]+\.js|phone_bg-[\w-]+\.wasm))$/,
    );
  const text = [...published()]
    .filter(([n]) => /\.(html|js|css|webmanifest)$/.test(n))
    .map(([, b]) => b.toString())
    .join("\n");
  expect(text).not.toMatch(/SharedArrayBuffer|__mock|localhost|\/Users\/|\/home\//);
  // Rust's panic messages can carry the paths of the computer that built it.
  const engine = names.find((n) => n.endsWith(".wasm"))!;
  const paths = published().get(engine)!.toString("latin1");
  expect([...new Set(paths.match(/\/(Users|home)\/[\w.-]+/g) ?? [])]).toEqual([]);
});
