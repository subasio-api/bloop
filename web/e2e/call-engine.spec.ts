// A call from the phone's own code to the real computer engine, which runs in a
// process of its own (crates/transfer-core/examples/call_host.rs). The channel
// is a real WebRTC one over loopback. The microphone is made up by the check: it
// hums. No real device is used.
import { chromium, expect, test, type Page } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { whyEnded, type CallEnd } from "../call";

// The first run may have to build the computer's side.
test.setTimeout(600_000);
const HOST = join(
  process.env.CARGO_TARGET_DIR ?? "target",
  "debug/examples/call_host",
);
test.beforeAll(() => {
  execFileSync(
    "cargo",
    "build --locked -p transfer-core --example call_host".split(" "),
    { stdio: "ignore" },
  );
});

type Now = {
  call: null | { state: string; why: string | null; they_muted: boolean };
  group: string;
  room: null | { seats: { device: string }[]; speaking: string[] };
  tally: null | [number, number, number];
  loudest: number;
  open: number;
};
type Rig = {
  page: Page;
  id: string;
  /** What the person at the computer does, and how it stands there then. */
  does(
    what:
      | "now"
      | "answer"
      | "decline"
      | "end"
      | "mute"
      | "block"
      | "share"
      | "unshare"
      | "enter"
      | "leave"
      | `draw ${number}`,
  ): Promise<Now>;
};
const phone = <T>(page: Page, what: string, arg?: unknown) =>
  page.evaluate(
    ([what, arg]) => (window as any).__phone[what as string](arg),
    [what, arg],
  ) as Promise<T>;

async function rig(microphone: boolean, check: (r: Rig) => Promise<void>) {
  const dir = mkdtempSync(join(tmpdir(), "bloop-call-"));
  const browser = await chromium.launch({
    args: [
      "--allow-loopback-in-peer-connection",
      "--autoplay-policy=no-user-gesture-required",
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1",
    ],
  });
  let host: ReturnType<typeof spawn> | undefined;
  try {
    const page = await (await browser.newContext()).newPage();
    const answers: ((line: string) => void)[] = [];
    const ask = (line: string) =>
      new Promise<string>((ok) => {
        answers.push(ok);
        host!.stdin!.write(`${line}\n`);
      });
    await page.exposeBinding("__details", async (_, sdp: string) =>
      Buffer.from(
        await ask(`offer ${Buffer.from(sdp).toString("base64")}`),
        "base64",
      ).toString(),
    );
    // Chromium's own made-up microphone never starts on some computers.
    await page.addInitScript((microphone) => {
      const w = window as any;
      w.__mics = [];
      navigator.mediaDevices.getUserMedia = async () => {
        if (!microphone) throw new DOMException("No", "NotAllowedError");
        const c = new AudioContext();
        await c.resume();
        const [tone, loud, slow, deep] = [
          c.createOscillator(),
          c.createGain(),
          c.createOscillator(),
          c.createGain(),
        ];
        // Louder and softer, like syllables.
        [tone.frequency.value, slow.frequency.value] = [300, 3];
        [loud.gain.value, deep.gain.value] = [0.3, 0.2];
        const to = c.createMediaStreamDestination();
        slow.connect(deep).connect(loud.gain);
        tone.connect(loud).connect(to);
        tone.start();
        slow.start();
        w.__mics.push(...to.stream.getTracks());
        return to.stream;
      };
    }, microphone);
    await page.goto("http://localhost:4173/call-check.html");
    await expect(page).toHaveTitle("ready");
    const key = await phone<string>(page, "start", Array(32).fill(9));
    host = spawn(HOST, [dir, key], { stdio: ["pipe", "pipe", "inherit"] });
    host.stdin!.on("error", () => {});
    const id = await new Promise<string>((ok) => {
      answers.push((line) => ok(line.slice(3)));
      createInterface({ input: host!.stdout! }).on("line", (line) =>
        answers.shift()?.(line),
      );
    });
    await phone(page, "open", id);
    await expect
      .poll(() => phone(page, "direct"), { timeout: 20_000 })
      .toBe(true);
    await check({
      page,
      id,
      does: async (what) => JSON.parse(await ask(what)) as Now,
    });
  } finally {
    await browser.close();
    if (host && host.exitCode === null) {
      // Windows deletes nothing that a program still has open.
      const ended = new Promise((ok) => host!.once("exit", ok));
      host.kill();
      await ended;
    }
    rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
  }
}
const there = (r: Rig) => async () => (await r.does("now")).call?.state;
const here = (r: Rig) => async () => {
  const now = await phone<{ state: string; why?: string }>(r.page, "now");
  return now.why ?? now.state;
};

test("a phone and a computer hear each other, twice on one connection", async () => {
  await rig(true, async (r) => {
    const { page } = r;
    for (const time of [1, 2]) {
      await phone(page, "call", r.id);
      await expect.poll(there(r)).toBe("ringing");
      await expect.poll(here(r)).toBe("ringing");
      expect((await r.does("now")).open).toBe(0);
      await r.does("answer");
      await expect.poll(here(r), { timeout: 10_000 }).toBe("talking");
      // The computer hears the browser hum, whole.
      await expect
        .poll(async () => (await r.does("now")).loudest, { timeout: 10_000 })
        .toBeGreaterThan(1e-4);
      // The browser hears the computer hum, as Opus.
      type Sound = {
        packets: number;
        energy: number;
        samples: number;
        made_up: number;
        codec: string;
        places: number;
      };
      const sound = () => phone<Sound>(page, "sound");
      const before = await sound();
      await page.waitForTimeout(2000);
      const after = await sound();
      expect(after.codec).toBe("audio/opus");
      expect(after.packets - before.packets).toBeGreaterThan(80);
      expect(after.energy - before.energy).toBeGreaterThan(0.001);
      // Nearly all of it is what was sent. When the clock of the second call
      // began again at zero, the browser took every packet for an old one.
      expect(after.made_up - before.made_up).toBeLessThan(
        (after.samples - before.samples) / 10,
      );
      expect(after.places).toBe(1);
      const [heard, , guessed] = (await r.does("now")).tally!;
      expect(heard).toBeGreaterThan(80);
      expect(guessed).toBeLessThan(heard / 10);

      if (time === 1) {
        // Muted on the phone: silence there, and it says so.
        await phone(page, "mute", true);
        await expect
          .poll(async () => (await r.does("now")).loudest, { timeout: 5000 })
          .toBeLessThan(1e-6);
        expect((await r.does("now")).call!.they_muted).toBe(true);
        await r.does("mute");
        await expect
          .poll(async () => (await phone<any>(page, "now")).muted)
          .toBe(true);
        await phone(page, "end");
        await expect.poll(there(r)).toBe("ended");
      } else {
        await r.does("end");
        await expect.poll(here(r)).toBe("over");
      }
      await expect.poll(async () => (await r.does("now")).open).toBe(0);
      // The phone let go of its microphone, too.
      expect(
        await page.evaluate(() =>
          (window as any).__mics.map((t: MediaStreamTrack) => t.readyState),
        ),
      ).toEqual(Array(time).fill("ended"));
    }
    expect(await phone(page, "direct")).toBe(true);
  });
});

test("a phone goes into the voice room of a group through a computer", async () => {
  await rig(true, async (r) => {
    const { page } = r;
    const { group } = await r.does("now");
    const inside = () => phone<boolean>(page, "inside", [r.id, group]);
    expect(await inside()).toBe(false);
    await phone(page, "enter", [r.id, group]);
    await expect.poll(here(r)).toBe("outside");
    // A group it is not in tells it nothing.
    expect(await phone(page, "inside", [r.id, "g:" + "0".repeat(32)])).toBe(
      false,
    );
    await r.does("enter");
    await expect.poll(inside).toBe(true);
    // Nothing rings: it is in at once, and both hear each other.
    await phone(page, "enter", [r.id, group]);
    await expect.poll(here(r), { timeout: 10_000 }).toBe("talking");
    await expect
      .poll(async () => (await r.does("now")).room!.speaking.length, {
        timeout: 10_000,
      })
      .toBe(2);
    expect((await r.does("now")).call).toBeNull();
    const energy = async () => (await phone<any>(page, "sound")).energy;
    const before = await energy();
    await page.waitForTimeout(1500);
    expect((await energy()) - before).toBeGreaterThan(0.001);
    // The computer goes, and with it the phone's way.
    await r.does("leave");
    await expect.poll(here(r)).toBe("over");
    await expect.poll(async () => (await r.does("now")).open).toBe(0);
  });
});

test("a window shown in a call arrives point for point, and ends with it", async () => {
  await rig(true, async (r) => {
    const { page } = r;
    await phone(page, "call", r.id);
    await expect.poll(there(r)).toBe("ringing");
    await r.does("answer");
    await expect.poll(here(r), { timeout: 10_000 }).toBe("talking");
    const seen = () => phone<any>(page, "seen");
    expect(await seen()).toBeNull();
    const points = (n: number) => ({
      app: "Editor",
      points: [
        [n, 0, 0, 255],
        [n, 130, 70, 255],
        [n, 199, 119, 255],
      ],
    });
    await r.does("draw 5");
    await r.does("share");
    await expect.poll(seen).toEqual(points(5));
    await r.does("draw 90");
    await expect.poll(seen).toEqual(points(90));
    // Shown a second time, it is there again.
    await r.does("unshare");
    await expect.poll(seen).toBeNull();
    await r.does("share");
    await expect.poll(seen).toEqual(points(90));
    await phone(page, "end");
    await expect.poll(there(r)).toBe("ended");
    expect(await seen()).toBeNull();
    expect(((await r.does("now")).call as any).shares).toBeNull();
  });
});

test("who does not answer, or may not be called, ends it plainly", async () => {
  await rig(true, async (r) => {
    await phone(r.page, "call", r.id);
    await expect.poll(there(r)).toBe("ringing");
    await r.does("decline");
    await expect.poll(here(r)).toBe("declined");
    await r.does("block");
    await phone(r.page, "call", r.id);
    await expect.poll(here(r)).toBe("not-allowed");
    expect((await r.does("now")).open).toBe(0);
  });
});

test("without the microphone nothing rings", async () => {
  await rig(false, async (r) => {
    await phone(r.page, "call", r.id);
    await expect.poll(here(r)).toBe("no-microphone");
    expect((await r.does("now")).call).toBeNull();
  });
});

test("every end is a plain sentence", () => {
  const all: CallEnd[] = [
    ...(["over", "declined", "no-answer", "busy", "not-allowed"] as const),
    ...(["off", "away", "lost", "no-channel", "no-microphone"] as const),
    ...(["no-sound", "moved", "outside"] as const),
  ];
  for (const why of all) {
    const text = whyEnded(why, "Studio");
    expect(text).toMatch(/^[A-Z].*\.$/);
    expect(text).not.toMatch(/ticket|relay|safety ID|peer|endpoint|node|ICE/);
  }
});
