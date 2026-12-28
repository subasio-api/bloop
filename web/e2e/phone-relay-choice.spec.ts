// The phone's personal relay: the rule (the desktop's, word for word), handing
// it to the engine before each start, the mover's restart on a change, and the
// screen's field on a stand-in engine in mock-app.html. A stand-in records what
// it is told; the real engine's check is `protocol::personal_relay_choice`. No
// socket opens: this does not show a real engine reaching a real relay.
import { expect, test, type Page } from "@playwright/test";
import {
  applyPersonalRelay,
  engineRelayProblem,
  MAX_RELAY_ADDRESS,
  PHONE_RELAY_HELP,
  RELAY_KEY,
  RELAY_SAVED,
  relayProblem,
  relayToSave,
  storedRelay,
} from "../relay.ts";
import { HomeMover } from "../home.ts";
import {
  MAX_RELAY_ADDRESS as DESKTOP_MAX,
  relayProblem as desktopProblem,
  relayToSave as desktopToSave,
} from "../../ui/settings-panel.tsx";

/** Accepts https addresses the way the engine does, refuses the rest. */
function standIn() {
  const told: string[] = [];
  return {
    told,
    use_relay(choice: string) {
      told.push(choice);
      const s = choice.trim();
      if (s && !s.toLowerCase().startsWith("https://"))
        throw new Error("Enter an address starting with https://");
      if (s.includes("public.example"))
        throw new Error(
          "That is a shared public relay; Bloop already uses those as the fallback",
        );
      return s;
    },
  };
}

test("a kept personal relay is handed to the engine before it starts", () => {
  expect(RELAY_KEY).toBe("bloop.relay");
  const e = standIn();
  expect(applyPersonalRelay(e, "https://relay.example.org/")).toBe(true);
  expect(e.told).toEqual(["https://relay.example.org/"]);
  // Nothing kept: the build's relays, and the engine is told so (a choice
  // cleared in this page must not linger in the engine).
  const none = standIn();
  expect(applyPersonalRelay(none, "")).toBe(false);
  expect(none.told).toEqual([""]);
});

test("a bad kept value never stops the phone and leaves the build's relays", () => {
  // Refused by the engine: cleared, not thrown.
  const e = standIn();
  expect(applyPersonalRelay(e, "http://relay.example.org")).toBe(false);
  expect(e.told).toEqual(["http://relay.example.org", ""]);
  // Not a string (storage edited by hand): treated as nothing kept.
  for (const odd of [
    null,
    42,
    { url: "https://x.example.org" },
    ["https://x"],
  ]) {
    const s = standIn();
    expect(applyPersonalRelay(s, odd)).toBe(false);
    expect(s.told).toEqual([""]);
    expect(storedRelay(odd)).toBe("");
  }
  // An engine built before the choice existed is left alone.
  expect(applyPersonalRelay({}, "https://relay.example.org/")).toBe(false);
  expect(applyPersonalRelay(null, "https://relay.example.org/")).toBe(false);
  expect(applyPersonalRelay(undefined, "https://relay.example.org/")).toBe(
    false,
  );
  // An engine that refuses even clearing still does not throw.
  const broken = {
    use_relay() {
      throw new Error("no");
    },
  };
  expect(applyPersonalRelay(broken, "https://relay.example.org/")).toBe(false);
});

test("the phone checks a typed address with the desktop's rules and words", () => {
  expect(MAX_RELAY_ADDRESS).toBe(DESKTOP_MAX);
  const long = `https://${"a".repeat(MAX_RELAY_ADDRESS)}.org`;
  const inputs = [
    "",
    "   ",
    "https://relay.example.org",
    " https://relay.example.org/ ",
    "HTTPS://Relay.Example.org",
    "http://relay.example.org",
    "relay.example.org",
    "https://a.example.org,https://b.example.org",
    "https://a.example.org https://b.example.org",
    "https://",
    "https://[bad",
    long,
  ];
  for (const s of inputs) {
    expect(relayProblem(s), s).toBe(desktopProblem(s));
    expect(relayToSave(s, ""), s).toBe(desktopToSave(s, ""));
    expect(relayToSave(s, "https://relay.example.org"), s).toBe(
      desktopToSave(s, "https://relay.example.org"),
    );
  }
  expect(relayProblem("http://x.org")).toBe(
    "Enter an address starting with https://",
  );
  expect(relayProblem(long)).toBe("That relay address is too long");
  expect(relayToSave(" https://relay.example.org ", "")).toBe(
    "https://relay.example.org",
  );
  // No change, or a problem: nothing to save. Empty clears a kept relay.
  expect(
    relayToSave("https://relay.example.org", "https://relay.example.org"),
  ).toBeNull();
  expect(relayToSave("", "https://relay.example.org")).toBe("");
  expect(relayToSave("", "")).toBeNull();
  expect(storedRelay(" https://relay.example.org ")).toBe(
    "https://relay.example.org",
  );
  // Calm, honest words: no password, no promise of speed.
  expect(PHONE_RELAY_HELP).toContain("no password is stored");
  expect(PHONE_RELAY_HELP).not.toMatch(/fast|!|token/i);
});

test("the engine's own refusal is asked without changing what the page uses", () => {
  const e = standIn();
  expect(
    engineRelayProblem(
      e,
      "https://public.example.net",
      "https://relay.example.org",
    ),
  ).toMatch(/shared public relay/);
  // Asked, then the kept choice handed back.
  expect(e.told).toEqual([
    "https://public.example.net",
    "https://relay.example.org",
  ]);
  const ok = standIn();
  expect(engineRelayProblem(ok, "https://mine.example.org", "")).toBe("");
  expect(ok.told).toEqual(["https://mine.example.org", ""]);
  // A refusal thrown as plain text, as wasm-bindgen may.
  const text = {
    use_relay(c: string) {
      if (c) throw "That is not a relay address";
      return "";
    },
  };
  expect(engineRelayProblem(text, "https://x.example.org", "")).toBe(
    "That is not a relay address",
  );
  // An engine without the hook only has the page's check.
  expect(engineRelayProblem({}, "https://x.example.org", "")).toBe("");
});

type Fake = {
  home(): string;
  connected(): boolean;
  close(): Promise<void>;
  shut: boolean;
};
function restartRig(
  over: Partial<{ fail: boolean; busyAfter: boolean; noReopen: boolean }> = {},
) {
  const make = (home: string): Fake => {
    const e: Fake = {
      shut: false,
      home: () => home,
      connected: () => true,
      close: async () => void (e.shut = true),
    };
    return e;
  };
  const s = {
    engine: make("public"),
    busy: false,
    tries: 0,
    swaps: 0,
    made: [] as Fake[],
  };
  const mover = new HomeMover<Fake>({
    engine: () => s.engine,
    busy: () => s.busy,
    open: async () => {
      throw new Error("a relay change never moves to the public relays");
    },
    reopen: over.noReopen
      ? undefined
      : async () => {
          s.tries++;
          if (over.fail) throw new Error("offline");
          if (over.busyAfter) s.busy = true;
          const e = make("own");
          s.made.push(e);
          return e;
        },
    swap: (next) => {
      s.swaps++;
      s.engine = next;
    },
  });
  return { s, mover };
}

test("a relay change starts a new engine only when nothing is moving", async () => {
  const { s, mover } = restartRig();
  const first = s.engine;
  s.busy = true;
  expect(await mover.restart()).toBe("busy");
  expect(s.tries).toBe(0);
  s.busy = false;
  expect(await mover.restart()).toBe("restarted");
  expect(s.swaps).toBe(1);
  expect(s.engine.home()).toBe("own");
  await expect.poll(() => first.shut).toBe(true);

  // It cannot start: the running engine stays, open.
  const failing = restartRig({ fail: true });
  const kept = failing.s.engine;
  expect(await failing.mover.restart()).toBe("failed");
  expect(failing.s.engine).toBe(kept);
  expect(kept.shut).toBe(false);

  // Something began while it started: the new one is closed unused.
  const late = restartRig({ busyAfter: true });
  const running = late.s.engine;
  expect(await late.mover.restart()).toBe("kept");
  expect(late.s.engine).toBe(running);
  expect(running.shut).toBe(false);
  await expect.poll(() => late.s.made[0].shut).toBe(true);

  // A rig that cannot start a second engine never swaps.
  const none = restartRig({ noReopen: true });
  expect(await none.mover.restart()).toBe("failed");
  expect(none.s.swaps).toBe(0);
});

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
type Mock = {
  push(change: object): void;
  closed: number;
  agains: number;
  ownBack: boolean;
  opens: boolean[];
  relays: string[];
  refuseRelay: string;
};
const mockOf = (page: Page) =>
  page.evaluate(() => {
    const m = (window as unknown as { __mock: Mock }).__mock;
    return {
      closed: m.closed,
      agains: m.agains,
      opens: [...m.opens],
      relays: [...m.relays],
    };
  });
const set = (page: Page, patch: Partial<Mock>) =>
  page.evaluate(
    (p) =>
      void Object.assign((window as unknown as { __mock: Mock }).__mock, p),
    patch,
  );
const push = (page: Page, change: object) =>
  page.evaluate(
    (c) => (window as unknown as { __mock: Mock }).__mock.push(c),
    change,
  );
const kept = (page: Page) =>
  page.evaluate(() =>
    JSON.parse(localStorage.getItem("bloop.relay") ?? "null"),
  );

async function open(page: Page, relay?: string) {
  await page.addInitScript(
    ([mac, relay]) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
      if (relay && localStorage.getItem("bloop.relay") === null)
        localStorage.setItem("bloop.relay", JSON.stringify(relay));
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
    [MAC, relay ?? ""] as const,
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
  // The new engine settles on the own relay, so nothing else moves it.
  await set(page, { ownBack: true });
  return errors;
}

const noOverflow = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth > innerWidth);

for (const [name, width, height] of [
  ["narrow", 320, 640],
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test(`the phone saves and clears its relay, restarting the engine, at ${name} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const errors = await open(page);
    await page.locator('[data-tab="settings"]').click();
    const box = page.locator("[data-relay-settings]");
    // Folded by default: most people never need it.
    await expect(box).not.toHaveAttribute("open", /.*/);
    await box.locator("summary").click();
    const field = box.getByLabel("Relay address");
    const save = box.getByRole("button", { name: "Save relay" });
    await expect(field).toBeVisible();
    await expect(field).toHaveValue("");
    await expect(save).toBeDisabled();
    await expect(box.getByRole("button", { name: "Clear" })).toHaveCount(0);

    // Checked as typed, with the desktop's words.
    await field.fill("http://relay.example.org");
    await expect(box.getByRole("alert")).toHaveText(
      "Enter an address starting with https://",
    );
    await expect(field).toHaveAttribute("aria-invalid", "true");
    await expect(save).toBeDisabled();

    await field.fill(" https://relay.example.org ");
    await expect(box.getByRole("alert")).toHaveCount(0);
    await expect(save).toBeEnabled();
    await save.click();
    await expect(box.locator("[data-relay-result]")).toHaveText(
      RELAY_SAVED.set,
    );
    await expect(box.locator("[data-relay-result]")).toHaveAttribute(
      "role",
      "status",
    );
    expect(await kept(page)).toBe("https://relay.example.org");
    // A second engine started on the kept relay, and the first was closed.
    await expect
      .poll(async () => (await mockOf(page)).relays)
      .toEqual(["", "https://relay.example.org"]);
    await expect.poll(async () => (await mockOf(page)).closed).toBe(1);
    expect((await mockOf(page)).opens).toEqual([false]);
    await expect(box.locator("summary")).toHaveText(
      "Your relay · relay.example.org",
    );
    await expect(field).toHaveValue("https://relay.example.org");
    await expect(save).toBeDisabled();

    // Clear goes back to the relays the build lists.
    await box.getByRole("button", { name: "Clear" }).click();
    await expect(box.locator("[data-relay-result]")).toHaveText(
      RELAY_SAVED.cleared,
    );
    expect(await kept(page)).toBe("");
    await expect
      .poll(async () => (await mockOf(page)).relays)
      .toEqual(["", "https://relay.example.org", ""]);
    await expect.poll(async () => (await mockOf(page)).closed).toBe(2);
    await expect(box.locator("summary")).toHaveText("Your relay");
    await expect(field).toHaveValue("");

    // Paired computers stay; the page fits.
    await expect(page.getByText("MacBook").first()).toBeAttached();
    expect(
      await page.evaluate(
        () => JSON.parse(localStorage.getItem("bloop.devices")!).length,
      ),
    ).toBe(1);
    expect(await noOverflow(page)).toBe(false);
    expect(errors).toEqual([]);
  });
}

test("a relay change is refused while a request waits, and when the engine refuses it", async ({
  page,
}) => {
  await page.setViewportSize({ width: 375, height: 812 });
  const errors = await open(page);
  await push(page, {
    id: "in-1",
    state: "Request",
    from: MAC.id,
    files: [{ name: "slides.pdf", size: 9 }],
    total: 9,
  });
  await expect(
    page.locator("section.panel", { hasText: "slides.pdf" }),
  ).toBeVisible();
  await page.locator('[data-tab="settings"]').click();
  const box = page.locator("[data-relay-settings]");
  await box.locator("summary").click();
  const field = box.getByLabel("Relay address");
  await field.fill("https://relay.example.org");
  await box.getByRole("button", { name: "Save relay" }).click();
  await expect(box.getByRole("alert")).toHaveText(RELAY_SAVED.busy);
  // Nothing kept, nothing restarted, the request still there.
  expect(await kept(page)).toBeNull();
  expect((await mockOf(page)).relays).toEqual([""]);
  expect((await mockOf(page)).agains).toBe(0);
  await expect(
    page.locator("section.panel", { hasText: "slides.pdf" }),
  ).toBeVisible();

  await push(page, { id: "in-1", state: "Declined" });
  // The engine knows the shared public relays; the page does not.
  const reason =
    "That is a shared public relay; Bloop already uses those as the fallback";
  await set(page, { refuseRelay: reason });
  await box.getByRole("button", { name: "Save relay" }).click();
  await expect(box.getByRole("alert")).toHaveText(reason);
  expect(await kept(page)).toBeNull();
  expect((await mockOf(page)).agains).toBe(0);

  // Typing again clears the old answer; now it saves.
  await set(page, { refuseRelay: "" });
  await field.fill("https://relay.example.org/");
  await expect(box.locator("[data-relay-result]")).toHaveCount(0);
  await box.getByRole("button", { name: "Save relay" }).click();
  await expect(box.locator("[data-relay-result]")).toHaveText(RELAY_SAVED.set);
  expect(await kept(page)).toBe("https://relay.example.org/");
  expect(errors).toEqual([]);
});

test("a relay kept from before is used from the first start and shown", async ({
  page,
}) => {
  const errors = await open(page, "https://home.example.org");
  expect((await mockOf(page)).relays[0]).toBe("https://home.example.org");
  await page.locator('[data-tab="settings"]').click();
  const box = page.locator("[data-relay-settings]");
  await expect(box.locator("summary")).toHaveText(
    "Your relay · home.example.org",
  );
  await box.locator("summary").click();
  await expect(box.getByLabel("Relay address")).toHaveValue(
    "https://home.example.org",
  );
  await expect(box.getByRole("button", { name: "Clear" })).toBeVisible();
  expect(errors).toEqual([]);
});
