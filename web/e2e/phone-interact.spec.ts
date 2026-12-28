// Bloop Interact and the windows of Bloop Reach on the phone's screens, on a
// stand-in engine: off shows, asks and keeps nothing, a call is made and ended
// here, and what a finger does becomes one plain touch.
import { expect, test, type Page } from "@playwright/test";
import { Fingers } from "../../ui/window-page.tsx";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const ID = "ab".repeat(32);
const LEASE = "0a".repeat(16);

async function launch(page: Page, kept: Record<string, string> = {}) {
  await page.addInitScript(
    ([id, kept]) => {
      const w = window as any;
      localStorage.setItem(
        "bloop.devices",
        JSON.stringify([{ id, name: "Studio", route: "r1" }]),
      );
      for (const [k, v] of Object.entries(kept))
        if (!localStorage.getItem(k)) localStorage.setItem(k, v);
      w.__mics = [];
      w.__asked = 0;
      navigator.mediaDevices.getUserMedia = async () => {
        w.__asked++;
        if (w.__refused) throw new DOMException("No", "NotAllowedError");
        const c = new AudioContext();
        const to = c.createMediaStreamDestination();
        w.__mics.push(...to.stream.getTracks());
        return to.stream;
      };
      // The descriptions of a stand-in channel mean nothing.
      RTCPeerConnection.prototype.setRemoteDescription = async () => {};
    },
    [ID, kept] as const,
  );
  await page.goto(`${ORIGIN}mock-app.html`);
  await expect(page.getByText("Studio").first()).toBeVisible();
}
const ON = { "bloop.interact": '{"on":true}' };
const hear = (page: Page, what: object | null) =>
  page.evaluate((w) => (window as any).__mock.call.hear(w), what);
const mock = <T>(page: Page, what: string) =>
  page.evaluate((k) => (window as any).__mock.call[k], what) as Promise<T>;
const show = (page: Page, bytes: number[]) =>
  page.evaluate((b) => (window as any).__mock.call.page(b), bytes);
const text = (o: object) => [0, ...new TextEncoder().encode(JSON.stringify(o))];
/** One picture of 70 by 65 points in one color, exact: four tiles. */
const exact = ([r, g, b]: number[]) => {
  const out = [2, 0, 0, 0, 1, 0, 70, 0, 65, 0, 4];
  for (const [i, n] of [64 * 64, 6 * 64, 64, 6].entries())
    out.push(0, i, ...Array(n).fill([r, g, b, 255]).flat());
  return out;
};

test("off by default, with nothing of it on the page, kept or asked", async ({
  page,
}) => {
  await launch(page);
  const call = page.getByRole("button", { name: "Call Studio" });
  await expect(call).toHaveCount(0);
  await page.locator('[data-tab="calls"]').click();
  const on = page.getByRole("button", { name: "Turn on Calls" });
  // Off, the page says what it is for and what the computer has to do.
  await expect(page.locator("main")).toContainText("allow this phone");
  await expect(page.locator("main")).toContainText("can’t be called yet");
  expect(
    await page.evaluate(() => localStorage.getItem("bloop.interact")),
  ).toBeNull();
  await on.click();
  await expect(call).toBeVisible();
  expect(await page.evaluate("window.__asked")).toBe(0);
  await page.locator('[data-tab="settings"]').click();
  const toggle = page.getByRole("switch", { name: "Calls" });
  await expect(toggle).toBeChecked();
  await toggle.uncheck();
  await page.locator('[data-tab="calls"]').click();
  await expect(call).toHaveCount(0);
});

test("a call, a window in it, a file for them, and the end", async ({
  page,
}) => {
  await launch(page, ON);
  await page.locator('[data-tab="calls"]').click();
  await page.evaluate(() => ((window as any).__mock.call.channel = true));
  await page.getByRole("button", { name: "Call Studio" }).click();
  await expect(page.getByRole("status")).toHaveText("Calling Studio…");
  await expect
    .poll(() => page.evaluate(() => (window as any).__mock.asked))
    .toContain("call:r1");
  await hear(page, { say: "ringing" });
  await expect(page.getByRole("status")).toHaveText("Ringing at Studio…");
  await hear(page, { say: "accepted" });
  await expect
    .poll(async () => (await mock<any[]>(page, "said")).map((s) => s.say))
    .toContain("offer");
  await hear(page, { say: "answer", sdp: "v=0" });
  await expect(page.getByRole("status")).toHaveText("Talking with Studio");
  await page.getByRole("button", { name: "Mute" }).click();
  expect(await mock<any[]>(page, "said")).toContainEqual({
    say: "muted",
    on: true,
  });
  // How much of the voice is lost is counted, so the picture can give way.
  await expect
    .poll(async () => await mock<any[]>(page, "said"), { timeout: 4000 })
    .toContainEqual({ say: "heard", lost: 0 });

  await show(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  await show(page, exact([200, 30, 40]));
  const picture = page.getByRole("img", { name: "Editor on Studio" });
  await expect(picture).toBeVisible();
  const box = (await picture.locator("canvas").first().boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  const marks = await mock<any[]>(page, "window");
  expect(marks[0]).toMatchObject({ say: "mark", ink: false, begins: true });
  expect(Math.abs(marks[0].x - 32768)).toBeLessThan(1500);
  await show(page, text({ say: "mode", mode: "voice-only" }));
  await expect(page.locator("main")).toContainText(
    "The picture is paused so that you can keep talking.",
  );
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/phone-call.png`,
    });
  await page.getByLabel("Files for Studio").setInputFiles({
    name: "plan.txt",
    mimeType: "text/plain",
    buffer: Buffer.from("hello"),
  });
  await expect(page.locator("main")).toContainText(
    "Sending plan.txt to Studio.",
  );
  expect(await page.evaluate(() => (window as any).__mock.sends)).toEqual([
    { route: "r1", names: ["plan.txt"], message: "" },
  ]);
  await show(page, text({ say: "over", why: "gone" }));
  await expect(picture).toHaveCount(0);
  await expect(page.locator("main")).toContainText("That window was closed.");

  await page.getByRole("button", { name: "Hang up" }).click();
  await expect(page.getByRole("button", { name: "Call Studio" })).toBeVisible();
  expect(await mock<any[]>(page, "said")).toContainEqual({ say: "bye" });
  expect(await mock(page, "freed")).toBe(1);
  expect(
    await page.evaluate(() =>
      (window as any).__mics.map((t: MediaStreamTrack) => t.readyState),
    ),
  ).toEqual(["ended"]);
});

test("why a call did not work, and calling again", async ({ page }) => {
  await launch(page, ON);
  await page.locator('[data-tab="calls"]').click();
  await page.getByRole("button", { name: "Call Studio" }).click();
  await expect(page.getByRole("alert")).toHaveText(
    "There is no direct connection to Studio. Use the same Wi-Fi and try again.",
  );
  expect(await page.evaluate("window.__asked")).toBe(0);
  await page.evaluate(() => {
    (window as any).__mock.call.channel = true;
    (window as any).__refused = true;
  });
  await page.getByRole("button", { name: "Call again" }).click();
  await expect(page.getByRole("alert")).toContainText(
    "Bloop can’t use the microphone.",
  );
  await page.getByRole("button", { name: "Back" }).click();
  await expect(page.getByRole("button", { name: "Call Studio" })).toBeVisible();
});

const allowed = {
  say: "allowed",
  leases: [{ id: LEASE, may: "all", until: 0, folders: [] }],
  approves: "yes",
  runs: [],
  notices: [],
};
/** The conversation is open, and nothing happened yet. */
const events = {
  say: "events",
  book: "b",
  events: [],
  now: {
    folder: "/Users/ada",
    home: "/Users/ada",
    system: "macos",
    shell: "zsh",
    task: null,
    model: {
      state: "off",
      name: "",
      there: [],
      offers: [],
      got: [0, 0],
      free: 1e11,
      trouble: "",
      boxed: true,
    },
  },
};
async function reach(page: Page) {
  await launch(page, { "bloop.reach": '{"on":true}' });
  await page.evaluate(
    ([allowed, events]) =>
      Object.assign((window as any).__mock.reach.answers, {
        hello: allowed,
        events,
        windows: {
          say: "windows",
          windows: [{ id: 7, app: "Editor", title: "main.rs" }],
        },
      }),
    [allowed, events] as const,
  );
  await page.locator('[data-tab="reach"]').click();
  await page.getByRole("button", { name: "Reach Studio" }).click();
}

test("a window is used with taps, drags and keys", async ({ page }) => {
  await reach(page);
  // Nothing is asked before the person wants to see something.
  const asks = () =>
    page.evaluate(() =>
      (window as any).__mock.reach.asks.map((a: any) => a.ask),
    );
  const windows = page.getByRole("button", { name: "Windows", exact: true });
  await expect(windows).toBeVisible();
  expect(await asks()).not.toContain("windows");
  await windows.click();
  await page.getByRole("button", { name: /main\.rs/ }).click();
  await expect
    .poll(() => page.evaluate(() => (window as any).__mock.asked))
    .toContain(`glass:${LEASE}:7`);
  await show(page, text({ say: "open", app: "Editor", title: "main.rs" }));
  await show(page, exact([20, 30, 40]));
  const glass = page.getByRole("application");
  const box = (await page.locator(".glass canvas").first().boundingBox())!;
  await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  const touches = async () =>
    (await mock<any[]>(page, "window"))
      .filter((u) => u.say === "touch")
      .map((u) => u.touch);
  await expect.poll(async () => (await touches()).length).toBe(2);
  const [down, up] = await touches();
  expect(down).toMatchObject({ do: "press", down: true, right: false });
  expect(up).toMatchObject({ do: "press", down: false, right: false });
  expect(Math.abs(down.x - 32768)).toBeLessThan(1500);
  await page.getByLabel("Type in the window").fill("ls -la");
  await page.getByRole("button", { name: "Type it" }).click();
  await page.getByRole("button", { name: "Enter" }).click();
  await page.getByRole("button", { name: "Copy" }).click();
  const with_ = (main: boolean) => ({ main, shift: false, alt: false });
  expect((await touches()).slice(2)).toEqual([
    { do: "text", text: "ls -la" },
    { do: "key", key: "enter", down: true, with: with_(false) },
    { do: "key", key: "enter", down: false, with: with_(false) },
    { do: "key", key: "c", down: true, with: with_(true) },
    { do: "key", key: "c", down: false, with: with_(true) },
  ]);
  await show(page, text({ say: "held", why: "person" }));
  await expect(page.locator("main")).toContainText("Someone is using Studio.");
  if (process.env.BLOOP_SHOTS)
    await page.screenshot({
      path: `${process.env.BLOOP_SHOTS}/phone-window.png`,
    });
  await show(page, text({ say: "over", why: "expired" }));
  await expect(page.getByRole("alert")).toContainText("The time is over.");
  await expect(glass).toHaveCount(0);
  await page.getByRole("button", { name: "Back to the computer" }).click();
  expect(await mock(page, "freed")).toBe(1);
});

test("without the permission there is no way to a window", async ({ page }) => {
  await reach(page);
  const windows = page.getByRole("button", { name: "Windows", exact: true });
  await expect(windows).toBeVisible();
  await page.evaluate(
    (a) => (window as any).__mock.reach.say("hello", { ...a, leases: [] }),
    allowed,
  );
  await expect(windows).toHaveCount(0);
  await expect(page.locator("main")).toContainText("Nothing is allowed yet.");
});

test("a finger clicks, holds or scrolls, and never two of them", () => {
  const sent: any[] = [];
  const f = new Fingers(
    (e) => ({ x: e.clientX, y: e.clientY }),
    () => 2,
    (t) => sent.push(t),
  );
  const at = (clientX: number, clientY: number) => ({ clientX, clientY });
  f.down(at(10, 10), 0);
  f.move(at(13, 14));
  f.up(100);
  expect(sent.splice(0)).toEqual([
    { do: "press", x: 10, y: 10, down: true, right: false },
    { do: "press", x: 10, y: 10, down: false, right: false },
  ]);
  f.down(at(10, 10), 0);
  f.up(700);
  expect(sent.splice(0).map((t) => t.right)).toEqual([true, true]);
  f.down(at(10, 10), 0);
  f.move(at(10, 30));
  f.move(at(10, 35));
  f.up(50);
  expect(sent.splice(0)).toEqual([
    { do: "scroll", x: 10, y: 10, dx: 0, dy: 40 },
    { do: "scroll", x: 10, y: 10, dx: 0, dy: 10 },
  ]);
  f.move(at(90, 90));
  f.up(60);
  expect(sent).toEqual([]);
});
