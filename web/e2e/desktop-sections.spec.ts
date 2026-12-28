// The places at the top of the desktop window: Messages, Calls and Reach can be
// found, say how they work, are turned on there, and list who they work with,
// with one press to allow somebody. The window runs for real in the browser; a
// stand-in answers for the core and keeps what it was asked.
import { expect, test, type Page } from "@playwright/test";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
/* eslint-disable @typescript-eslint/no-explicit-any */
const PHONE = "ab".repeat(32);
const MAC = "cd".repeat(32);

async function launch(page: Page, connected = true) {
  await page.addInitScript(
    ({ PHONE, MAC, connected }) => {
      const w = window as any;
      const person = (key: string, name: string, may: boolean) => ({
        id: key.slice(0, 4),
        name,
        color: "",
        notes: "",
        root: null,
        root_claim: null,
        tier: "own",
        perms: { message: may, interact: may },
        effective: { message: may, interact: may },
        offered: { message: true, interact: true },
        muted: false,
        hold_paused: false,
        hold_quota: 1,
        hold_expiry_ms: 1,
        devices: [
          {
            key,
            name,
            kind: "computer",
            caps: [],
            reach: "unknown",
            last_seen: 0,
            replaces: null,
          },
        ],
        last_seen: 0,
      });
      // Devices saved before their own could write have it still off.
      const people = connected
        ? [person(PHONE, "My iPhone", false), person(MAC, "Studio", true)]
        : [];
      const snap: any = {
        seq: 1,
        sharing: false,
        version: "1.2.3",
        name: "Test Mac",
        key: "k",
        id: "ef".repeat(32),
        online: true,
        relayStatus: "Connected",
        discovery: true,
        presence: {
          [PHONE]: { state: "Unreachable", route: "", rtt: 0 },
          [MAC]: { state: "Reachable", route: "LAN", rtt: 1 },
        },
        warnings: [],
        folder: "/tmp",
        peers: [],
        args: [],
        jobs: [],
        history: [
          {
            id: "h1",
            at: 1e12,
            state: "Complete",
            sending: true,
            peer: PHONE,
            file: "Note.txt",
            count: 1,
            total: 4,
            done: 4,
            notes: [],
            error: "",
            message: "",
            route: "",
            transfer: "a".repeat(64),
          },
        ],
        held: [],
        pairing: null,
        preparing: null,
        modules: ["message", "interact", "reach"],
        people: { alerts: [], hold_total: 1e10, people },
        prefs: {
          light: true,
          offline: false,
          trusted: [],
          login: false,
          phones: [PHONE],
          saved: connected ? { [PHONE]: "My iPhone", [MAC]: "Studio" } : {},
          modules: {},
        },
      };
      w.__asked = [];
      w.isTauri = true;
      w.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: () => 1,
        invoke: async (cmd: string, a: any = {}) => {
          if (cmd !== "command") return 1;
          if (a.op !== "snapshot") w.__asked.push([a.op, a.value]);
          if (a.op === "module") {
            const { name, on } = JSON.parse(a.value);
            snap.prefs.modules[name] = on;
            const [key, view] = {
              message: [
                "messages",
                { changes: 0, unread: { cdcd: 2 }, typing: [], holds: false },
              ],
              interact: ["call", { now: null }],
              reach: ["reach", { devices: [], shortcut: null, damaged: false }],
            }[name as string] as [string, object];
            if (on) snap[key] = view;
            else delete snap[key];
          }
          if (a.op === "people") {
            const { person: id, perm, on } = JSON.parse(a.value);
            const p = people.find((p) => p.id === id)! as any;
            p.perms[perm] = p.effective[perm] = on;
          }
          snap.seq++;
          return a.op === "snapshot" ? structuredClone(snap) : null;
        },
      };
    },
    { PHONE, MAC, connected },
  );
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await page.goto(DESKTOP);
  await expect(page.getByRole("navigation").getByRole("button")).toHaveText([
    "Send",
    "Messages",
    "Calls",
    "Reach",
  ]);
  return errors;
}
const go = (page: Page, name: string) =>
  page.getByRole("navigation").getByRole("button", { name }).click();
const asked = (page: Page, op: string) =>
  page.evaluate(
    (op) =>
      (window as any).__asked
        .filter(([o]: string[]) => o === op)
        .map(([, v]: string[]) => JSON.parse(v)),
    op,
  );

test("each place explains itself, turns on there, and lists who it is for", async ({
  page,
}) => {
  const errors = await launch(page);
  for (const [name, module] of [
    ["Messages", "message"],
    ["Calls", "interact"],
    ["Reach", "reach"],
  ]) {
    await go(page, name);
    const here = page.getByRole("region", { name });
    await expect(here.getByRole("listitem")).toHaveCount(3);
    await here.getByRole("button", { name: `Turn on ${name}` }).click();
    expect((await asked(page, "module")).at(-1)).toEqual({
      name: module,
      on: true,
    });
    await expect(here.locator(".rows")).toContainText("My iPhone");
  }
  // This computer, and what is the person's own. Nothing is allowed by itself.
  const reach = page.getByRole("region", { name: "Reach" });
  await expect(reach.locator(".rows > li")).toHaveCount(3);
  await expect(reach).toContainText("May not use this computer yet");
  await reach.getByRole("button", { name: "Reach for My iPhone" }).click();
  await expect(
    page.getByRole("dialog", { name: "Reach for My iPhone" }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test("one press allows an own device that was saved before it could write", async ({
  page,
}) => {
  await launch(page);
  await go(page, "Messages");
  await page.getByRole("button", { name: "Turn on Messages" }).click();
  await expect(
    page.getByRole("button", { name: "Messages with Studio, 2 new" }),
  ).toBeVisible();
  await page
    .getByRole("button", { name: "Allow messages with My iPhone" })
    .click();
  expect(await asked(page, "people")).toEqual([
    { do: "permission", person: "abab", perm: "message", on: true },
  ]);
  await page.getByRole("button", { name: "Messages with My iPhone" }).click();
  await expect(page.getByRole("dialog", { name: "My iPhone" })).toBeVisible();
  await page.getByRole("button", { name: "Close" }).click();

  await go(page, "Calls");
  await page.getByRole("button", { name: "Turn on Calls" }).click();
  await page
    .getByRole("button", { name: "Allow calls with My iPhone" })
    .click();
  // It may call; it cannot be called, and the row says so.
  await expect(page.getByText("A phone can’t be called yet.")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Call / })).toHaveCount(1);

  // The card of a device has all it can do, Reach beside Message.
  await go(page, "Reach");
  await page.getByRole("button", { name: "Turn on Reach" }).click();
  await go(page, "Send");
  const card = page.locator(".peer-line", { hasText: "My iPhone" });
  await expect(card.locator(".peer-does button")).toHaveText([
    "Message",
    "Reach",
  ]);
  await expect(card).toContainText("Open Bloop on it to receive");
});

test("with nothing connected each place leads to connecting", async ({
  page,
}) => {
  await launch(page, false);
  for (const name of ["Messages", "Calls", "Reach"]) {
    await go(page, name);
    await page.getByRole("button", { name: `Turn on ${name}` }).click();
    await expect(
      page
        .getByRole("region", { name })
        .getByRole("button", { name: /^Connect a / }),
    ).toBeVisible();
  }
});

test("what was typed under Send is still there after a look elsewhere", async ({
  page,
}) => {
  await launch(page);
  await page.getByRole("button", { name: /Transfer history/ }).click();
  // The history shows a Reply field only for the entry somebody answers.
  await expect(page.getByRole("textbox", { name: /^Reply to/ })).toHaveCount(0);
  await page
    .getByRole("button", { name: "Reply to My iPhone about Note.txt" })
    .click();
  await page
    .getByRole("textbox", { name: "Reply to My iPhone" })
    .fill("Half a th");
  await go(page, "Calls");
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await go(page, "Send");
  await expect(
    page.getByRole("textbox", { name: "Reply to My iPhone" }),
  ).toHaveValue("Half a th");
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.locator("[data-version]")).toHaveText("1.2.3");
});
