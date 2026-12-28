// The safety ID of this computer, which a person compares with the one on a phone.
// The core sends it in its four groups already, and the full key beside it.
import { expect, test } from "@playwright/test";
import { safety } from "../../ui/people-view.tsx";

const DESKTOP = process.env.BLOOP_TEST_DESKTOP ?? "http://localhost:4174/";
const KEY = "e56e69715d73e089" + "0".repeat(48);
const SHOWN = "E56E 6971 5D73 E089";

test("a safety ID reads the same however it came", () => {
  expect(safety(KEY)).toBe(SHOWN);
  expect(safety(SHOWN)).toBe(SHOWN);
});

test("the window shows the ID the phone shows, and lists itself for a relay", async ({
  page,
}) => {
  await page.addInitScript(
    ([KEY, SHOWN]) => {
      const w = window as any;
      w.__copied = [];
      w.isTauri = true;
      w.__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { label: "main", windowLabel: "main" },
        },
        transformCallback: () => 1,
        invoke: async (cmd: string, { op, value }: any = {}) => {
          if (cmd !== "command") return 1;
          if (op === "copy") w.__copied.push(value);
          if (op !== "snapshot") return null;
          return {
            seq: 1,
            sharing: false,
            version: "0.0.0",
            name: "Studio",
            key: `${KEY}@relay.example`,
            id: SHOWN,
            online: true,
            relayStatus: "Connected",
            relays: ["https://relay.example/"],
            home: "own",
            discovery: true,
            presence: {},
            warnings: [],
            folder: "/tmp",
            peers: [],
            args: [],
            jobs: [],
            history: [],
            held: [],
            pairing: { code: "786-eagle-kettle-jester", error: "", peer: null },
            preparing: null,
            modules: [],
            people: { alerts: [], hold_total: 0, people: [] },
            prefs: {
              light: true,
              offline: false,
              trusted: [],
              login: false,
              saved: {},
              relay: "https://relay.example",
            },
          };
        },
      };
    },
    [KEY, SHOWN] as const,
  );
  await page.goto(DESKTOP);
  await page.getByRole("button", { name: "Connect a phone" }).click();
  await expect(page.locator("[data-safety] code")).toHaveText(SHOWN);
  await page.getByRole("button", { name: "Close" }).click();
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByText(SHOWN)).toBeVisible();
  await page
    .locator("details", { hasText: "Copy list" })
    .first()
    .evaluate((d: HTMLDetailsElement) => {
      d.open = true;
    });
  await page.getByRole("button", { name: "Copy list" }).click();
  await expect
    .poll(() => page.evaluate("window.__copied[0]"))
    .toContain(`"${KEY}", # This computer (Studio)`);
});
