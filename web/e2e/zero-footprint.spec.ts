// With every optional module off, the window shows of each only its place at the
// top and its switch in Settings, and asks the core nothing about it. Every
// element, attribute and word is compared with `zero-footprint.json`, first
// recorded at the tag v0.6.0, with a trusted friend saved who is allowed
// everything. A deliberate change to a core screen is recorded again with
// BLOOP_RECORD=1, and the difference reviewed. Recorded again on 2026-12-27:
// the row of places, Settings in sections with About, and the Reply field of the
// history behind a button. On 2027-01-01: the switch for “Send with Bloop”. The
// questions to the core (`asked`) are those of 0.6.0.
import { expect, test, type Page } from "@playwright/test";
import { existsSync, readFileSync, writeFileSync } from "node:fs";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const BASELINE = new URL("./zero-footprint.json", import.meta.url);

const KEY = "ab".repeat(32);
const every = {
  auto_accept: true,
  away_hold: true,
  message: true,
  interact: true,
  clipboard: false,
};
const snapshot = {
  seq: 1,
  sharing: false,
  version: "0.0.0",
  name: "Test Mac",
  key: "k",
  id: "AAAA BBBB",
  online: true,
  relayStatus: "Connected",
  discovery: true,
  presence: { [KEY]: { state: "Reachable", route: "LAN", rtt: 1 } },
  warnings: [],
  folder: "/tmp",
  peers: [{ id: KEY, name: "Maya’s Mac" }],
  args: [],
  jobs: [],
  history: [],
  held: [],
  pairing: null,
  preparing: null,
  modules: ["message", "interact", "reach"],
  people: {
    alerts: [],
    hold_total: 10 * 2 ** 30,
    people: [
      {
        id: "p1",
        name: "Maya",
        color: "",
        notes: "",
        root: null,
        root_claim: null,
        tier: "trusted",
        perms: every,
        effective: every,
        offered: every,
        muted: false,
        hold_paused: false,
        hold_quota: 2 ** 31,
        hold_expiry_ms: 7 * 24 * 60 * 60 * 1000,
        devices: [
          {
            key: KEY,
            name: "Maya’s Mac",
            kind: "computer",
            caps: ["0.7.0"],
            reach: "online",
            last_seen: 0,
            replaces: null,
          },
        ],
        last_seen: 0,
      },
    ],
  },
  prefs: {
    light: true,
    offline: false,
    trusted: [KEY],
    login: false,
    saved: { [KEY]: "Maya’s Mac" },
  },
};

async function launch(page: Page) {
  await page.addInitScript((snapshot) => {
    const w = window as unknown as Record<string, unknown>;
    const asked = new Set<string>();
    w.__asked = asked;
    w.isTauri = true;
    w.__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { label: "main", windowLabel: "main" },
      },
      transformCallback: () => 1,
      invoke: async (
        cmd: string,
        args: { op?: string; event?: string } = {},
      ) => {
        asked.add([cmd, args.op ?? args.event ?? ""].join(" ").trim());
        if (cmd !== "command") return 1;
        return args.op === "snapshot" ? structuredClone(snapshot) : null;
      },
    };
  }, snapshot);
  await page.goto(DESKTOP);
  await expect(page.locator("main")).toContainText("Maya");
}

/** The page as one line per element: depth, tag, attributes, own words. */
const outline = (page: Page) =>
  page.evaluate(() => {
    const lines: string[] = [];
    const walk = (e: Element, depth: number) => {
      const attributes = [...e.attributes]
        .map((a) => `${a.name}=${JSON.stringify(a.value)}`)
        .sort()
        .join(" ");
      const words = [...e.childNodes]
        .filter((n) => n.nodeType === Node.TEXT_NODE)
        .map((n) => n.textContent)
        .join("|");
      lines.push(
        `${" ".repeat(depth)}${e.localName} ${attributes} ${words}`.trimEnd(),
      );
      for (const child of e.children) walk(child, depth + 1);
    };
    walk(document.getElementById("root")!, 0);
    return lines;
  });

test("with every module off the window is exactly the recorded one, and asks what 0.6.0 asked", async ({
  page,
}) => {
  // Whatever Settings writes for this computer's shortcut key.
  await page.addInitScript(() =>
    Object.defineProperty(navigator, "platform", { get: () => "MacIntel" }),
  );
  await launch(page);
  const seen: Record<string, string[]> = { main: await outline(page) };
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByText("Clipboard shortcut")).toBeVisible();
  seen.settings = await outline(page);
  await page.getByRole("button", { name: "Manage devices" }).click();
  await expect(page.getByText("Trusted friend").first()).toBeAttached();
  seen.devices = await outline(page);
  seen.asked = (
    (await page.evaluate("[...window.__asked]")) as string[]
  ).sort();

  // The additions: a switch that is off, and what it is for.
  for (const [name, words] of [
    ["Messages", /^small  ?Write to your own devices/],
    ["Calls", /^small  ?Call your own computers/],
    ["Reach", /^small  ?Tell this computer what to do/],
  ] as const) {
    const from = seen.settings.findIndex(
      (l) => l.trim().startsWith("label") && l.endsWith(` ${name}`),
    );
    expect(from).toBeGreaterThan(0);
    const added = seen.settings.splice(from - 1, 4);
    expect(added[0].trim()).toBe("div");
    expect(added[2].trim()).toBe('input type="checkbox"');
    expect(added[3].trim()).toMatch(words);
  }

  if (process.env.BLOOP_RECORD)
    writeFileSync(BASELINE, JSON.stringify(seen, null, 1) + "\n");
  expect(existsSync(BASELINE)).toBe(true);
  expect(seen).toEqual(JSON.parse(readFileSync(BASELINE, "utf8")));
});
