// Bloop Reach from the phone's page to a program that really runs. The page is
// the built one on an https address, the engine is the phone's, the computer is
// the real engine in a process of its own (crates/transfer-core/examples/
// reach_host.rs) and the passkey is one the browser makes up. The check only
// carries packets between the two, so there is no network.
import { chromium, expect, test, type Page } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:https";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { createInterface } from "node:readline";

test.skip(process.platform === "win32", "It runs small shell programs.");
// The first run may have to build the computer's side.
test.setTimeout(600_000);

const SITE = "target/web-test";
const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
};
const HOST = join(
  process.env.CARGO_TARGET_DIR ?? "target",
  "debug/examples/reach_host",
);

test.beforeAll(() => {
  execFileSync(
    "cargo",
    "build --locked -p transfer-core --example reach_host".split(" "),
    { stdio: "ignore" },
  );
});

type Rig = {
  page: Page;
  work: string;
  record(): { event: { what: string } }[];
  /** What the person at the computer does. */
  does(
    what: "look" | "run" | "yes" | "stop" | "glass" | `draw ${number}`,
  ): Promise<void>;
  /** What was touched on the computer, had it a mouse. */
  touched: { do: string }[];
};
async function rig(address: string, check: (r: Rig) => Promise<void>) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "bloop-reach-")));
  mkdirSync(join(dir, "work"));
  const [key, cert] = [join(dir, "key.pem"), join(dir, "cert.pem")];
  execFileSync(
    "openssl",
    [
      "req",
      "-x509",
      "-newkey",
      "rsa:2048",
      "-nodes",
      "-days",
      "1",
      "-subj",
      "/CN=bloop",
    ].concat(["-keyout", key, "-out", cert]),
    { stdio: "ignore" },
  );
  const site = createServer(
    { key: readFileSync(key), cert: readFileSync(cert) },
    (req, res) => {
      const path = new URL(req.url!, address).pathname;
      const file = resolve(SITE, `.${path}`);
      if (!file.startsWith(resolve(SITE)) || !existsSync(file))
        return void res.writeHead(404).end();
      res.writeHead(200, {
        "content-type": TYPES[extname(file)] ?? "text/plain",
      });
      res.end(readFileSync(file));
    },
  );
  await new Promise<void>((ok) => site.listen(0, "127.0.0.1", ok));
  const { host, hostname, port } = new URL(address);
  const browser = await chromium.launch({
    args: [
      `--host-resolver-rules=MAP ${port ? host : `${hostname}:443`} 127.0.0.1:${(site.address() as AddressInfo).port}, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1`,
      "--ignore-certificate-errors",
    ],
  });
  let computer: ReturnType<typeof spawn> | undefined;
  let over = false;
  try {
    const context = await browser.newContext({
      viewport: { width: 375, height: 812 },
    });
    const page = await context.newPage();
    const cdp = await context.newCDPSession(page);
    await cdp.send("WebAuthn.enable");
    await cdp.send("WebAuthn.addVirtualAuthenticator", {
      options: {
        protocol: "ctap2",
        transport: "internal",
        hasUserVerification: true,
        isUserVerified: true,
        automaticPresenceSimulation: true,
      },
    });
    const say = (line: string) => computer?.stdin?.write(`${line}\n`);
    await page.exposeBinding("__packet", (_, text: string) => say(`p ${text}`));
    await page.goto(`${address}/reach-check.html`);
    await expect(page).toHaveTitle("ready");
    const phone = await page.evaluate(() =>
      (window as any).__phone.start(Array(32).fill(5)),
    );
    const child = spawn(HOST, [dir, phone], {
      stdio: ["pipe", "pipe", "inherit"],
    });
    computer = child;
    // Packets may still be on their way to it when the check is over.
    child.stdin!.on("error", (e) => {
      if (!over) throw e;
    });
    const touched: { do: string }[] = [];
    const waiting: ((line: string) => void)[] = [];
    let named: (id: string) => void = () => {};
    const id = new Promise<string>((ok) => (named = ok));
    createInterface({ input: child.stdout! }).on("line", (line) => {
      if (line.startsWith("p "))
        void page
          .evaluate((t) => (window as any).__phone.received(t), line.slice(2))
          .catch(() => {});
      else if (line.startsWith("t ")) touched.push(JSON.parse(line.slice(2)));
      else if (line.startsWith("id ")) named(line.slice(3));
      else waiting.shift()?.(line);
    });
    await page.evaluate((id) => (window as any).__phone.show(id), await id);
    await check({
      page,
      touched,
      work: join(dir, "work"),
      record: () =>
        readFileSync(join(dir, "store/reach-log/reach.log"), "utf8")
          .trim()
          .split("\n")
          .map((l) => JSON.parse(l.slice(65))),
      does: async (what) => {
        const did = new Promise<string>((ok) => waiting.push(ok));
        say(what);
        expect(await did).toBe(`did ${what.split(" ")[0]} None`);
      },
    });
  } finally {
    over = true;
    await browser.close();
    computer?.kill();
    site.closeAllConnections();
    site.close();
    rmSync(dir, { recursive: true, force: true });
  }
}
const button = (page: Page, name: string) =>
  page.getByRole("button", { name, exact: true });
async function propose(page: Page, line: string) {
  await page.getByLabel("Command", { exact: true }).fill(line);
  await button(page, "Review").click();
  await expect(
    page.getByRole("group", { name: "Approve this command" }),
  ).toBeVisible();
}
const events = (r: Rig) => r.record().map((e) => e.event.what);

test("a passkey approves exactly one command, which runs, and Stop ends everything", async () => {
  await rig("https://subasio-api.github.io", async (r) => {
    const { page } = r;
    await expect(page.getByText("Nothing is allowed yet")).toBeVisible();
    await r.does("look");
    await expect(page.getByLabel("How it is doing")).toContainText("Memory");
    // Looking is all there is: no way to ask for a command.
    await expect(page.getByLabel("Commands", { exact: true })).toHaveCount(0);

    await r.does("run");
    await button(page, "Set up approving").click();
    await expect(page.getByText("Now choose Allow on Studio.")).toBeVisible();
    await expect(page.getByLabel("Command", { exact: true })).toHaveCount(0);
    await r.does("yes");

    await propose(
      page,
      `sh -c 'echo "in $PWD"; echo "ünder $1"; touch made' x '$(id)'`,
    );
    const card = page.getByRole("group", { name: "Approve this command" });
    await expect(card).toContainText('"$(id)"');
    await expect(card).toContainText("\\u{fc}nder");
    await expect(card).toContainText(`"${r.work}"`);
    expect(existsSync(join(r.work, "made"))).toBe(false);
    if (process.env.BLOOP_SHOTS)
      await page.screenshot({
        path: `${process.env.BLOOP_SHOTS}/phone-card.png`,
      });
    await button(page, "Approve").click();
    const output = page.getByLabel("What it wrote");
    await expect(output).toContainText(`in ${r.work}`);
    await expect(output).toContainText("ünder $(id)");
    await expect(page.getByRole("status")).toHaveText("Done");
    expect(existsSync(join(r.work, "made"))).toBe(true);
    await button(page, "Back to the computer").click();
    await expect(page.getByLabel("What happened")).toContainText("is done");

    // No is no: nothing starts.
    await propose(page, "touch refused");
    await button(page, "Don’t run").click();
    await expect(page.getByLabel("Command", { exact: true })).toBeVisible();
    await expect.poll(() => events(r)).toContain("declined");
    expect(existsSync(join(r.work, "refused"))).toBe(false);

    // The computer's stop reaches what runs and what is shown, at once.
    await propose(page, "sleep 1000");
    await button(page, "Approve").click();
    await expect(page.getByRole("status")).toHaveText("Running");
    await expect
      .poll(() => events(r).filter((e) => e === "running").length)
      .toBe(2);
    await r.does("stop");
    await expect
      .poll(() => events(r).at(-1), { timeout: 5000 })
      .toBe("finished");
    expect(events(r)).toContain("killed");
    await button(page, "Back to the computer").click();
    await expect(page.getByText("Nothing is allowed yet")).toBeVisible();
    await expect(page.getByLabel("How it is doing")).toHaveCount(0);
    const approved = r.record().filter((e) => e.event.what === "approved");
    expect(approved.map((e: any) => e.event.kind)).toEqual([
      "passkey",
      "passkey",
    ]);
  });
});

test("on a page from home a key the browser keeps approves instead", async () => {
  await rig("https://192.168.1.20:8443", async (r) => {
    const { page } = r;
    await r.does("run");
    await button(page, "Set up approving").click();
    await expect(page.getByText("Now choose Allow on Studio.")).toBeVisible();
    await r.does("yes");
    // Neither this page nor anything else in the browser can read it.
    const kept = await page.evaluate(async () => {
      const db = await new Promise<IDBDatabase>((ok) => {
        const r = indexedDB.open("bloop-reach");
        r.onsuccess = () => ok(r.result);
      });
      const [key] = await new Promise<CryptoKey[]>((ok) => {
        const r = db.transaction("keys").objectStore("keys").getAll();
        r.onsuccess = () => ok(r.result);
      });
      const out = await crypto.subtle.exportKey("pkcs8", key).then(
        () => "read",
        () => "kept",
      );
      return [key.type, key.extractable, out];
    });
    expect(kept).toEqual(["private", false, "kept"]);
    await propose(page, "echo hello");
    await button(page, "Approve").click();
    await expect(page.getByLabel("What it wrote")).toContainText("hello");
    expect(r.record().find((e) => e.event.what === "approved")).toMatchObject({
      event: { kind: "web-crypto" },
    });
  });
});

test("a window is seen point for point, used, and gone with Stop", async () => {
  await rig("https://subasio-api.github.io", async (r) => {
    const { page } = r;
    await r.does("draw 5");
    await r.does("glass");
    await button(page, "Show its windows").click();
    await page.getByRole("button", { name: /main\.rs/ }).click();
    const seen = () =>
      page.evaluate(() => {
        const c = document.querySelector<HTMLCanvasElement>(".glass canvas");
        if (!c?.width) return null;
        const pen = c.getContext("2d")!;
        return [
          [0, 0],
          [130, 70],
          [199, 119],
        ].map(([x, y]) => [...pen.getImageData(x, y, 1, 1).data]);
      });
    const points = (n: number) => [
      [n, 0, 0, 255],
      [n, 130, 70, 255],
      [n, 199, 119, 255],
    ];
    await expect.poll(seen).toEqual(points(5));
    await r.does("draw 90");
    await expect.poll(seen).toEqual(points(90));
    await page.getByRole("application").click();
    await page.getByLabel("Type in the window").fill("ls");
    await button(page, "Type it").click();
    await expect.poll(() => r.touched.map((t) => t.do)).toEqual([
      "press",
      "press",
      "text",
    ]);
    expect(events(r)).toContain("input-began");
    await r.does("stop");
    await expect(page.getByLabel("Type in the window")).toHaveCount(0);
    await expect(page.locator(".glass canvas")).toHaveCount(0);
  });
});

test("a command goes on while the phone is away, and its output is picked up", async () => {
  await rig("https://subasio-api.github.io", async (r) => {
    const { page } = r;
    const hide = (hidden: boolean) =>
      page.evaluate((hidden) => {
        Object.defineProperty(document, "hidden", {
          configurable: true,
          get: () => hidden,
        });
        document.dispatchEvent(new Event("visibilitychange"));
      }, hidden);
    const go = (name: string) => writeFileSync(join(r.work, name), "");
    await r.does("run");
    await button(page, "Set up approving").click();
    await expect(page.getByText("Now choose Allow on Studio.")).toBeVisible();
    await r.does("yes");
    const until = (name: string) =>
      `while [ ! -e ${name} ]; do sleep 0.05; done`;
    await propose(
      page,
      `sh -c 'echo ünö; ${until("a")}; echo two; ${until("b")}; echo three'`,
    );
    await button(page, "Approve").click();
    const output = page.getByLabel("What it wrote");
    await expect(output).toHaveText("ünö");
    // Away while it writes, and back while it still runs.
    await hide(true);
    go("a");
    await page.waitForTimeout(2500);
    await hide(false);
    await expect(output).toHaveText("ünö two", { timeout: 15_000 });
    await expect(page.getByRole("status")).toHaveText("Running");
    // Away while it ends.
    await hide(true);
    go("b");
    await expect.poll(() => events(r).at(-1)).toBe("finished");
    await hide(false);
    await expect(output).toHaveText("ünö two three", { timeout: 15_000 });
    await expect(page.getByRole("status")).toHaveText("Done");
  });
});
