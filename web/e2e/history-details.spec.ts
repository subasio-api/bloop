// Offline checks of what the phone's recent list says about an entry: the
// route it took and the names of its files, folded under the row. mock-app.html
// runs the app's own Shell on a stand-in engine; no socket opens. This shows the
// list and what is stored, not a real connection type on a real network.
import { expect, test, type Page } from "@playwright/test";
import { describe, load, routeOf, type Past } from "../history.ts";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const mac = { id: MAC.id, name: MAC.name };

test.describe("route and file rules", () => {
  const entry = (over: Partial<Past> = {}) => ({
    id: "x",
    at: 1,
    sending: true,
    device: "mac",
    name: "MacBook",
    names: ["a.jpg"],
    count: 1,
    total: 5,
    state: "Complete",
    ...over,
  });

  test("the route comes only from what the engine reported", () => {
    expect(routeOf(true)).toBe("Direct");
    expect(routeOf(false)).toBe("Relay");
    expect(routeOf(undefined)).toBeUndefined();
  });

  test("a description keeps the route and still never the note", () => {
    const t = {
      id: "x",
      state: "Complete",
      sending: true,
      total: 5,
      ...({ message: "secret note" } as object),
    };
    const p = describe(t, mac, ["a.jpg"], 1, { route: "Direct" })!;
    expect(p.route).toBe("Direct");
    expect(JSON.stringify(p)).not.toContain("secret note");
    expect("route" in describe(t, mac, ["a.jpg"], 1)!).toBe(false);
  });

  test("a stored route survives a reload; an unknown one is dropped", () => {
    const [a, b, c] = load([
      entry({ id: "a", route: "Direct" } as object),
      entry({ id: "b", route: "<b>x</b>" } as object),
      entry({ id: "c" }),
    ]);
    expect(a.route).toBe("Direct");
    expect(b.route).toBeUndefined();
    expect("route" in b).toBe(false);
    expect("route" in c).toBe(false);
  });
});

async function open(page: Page, history: object[]) {
  await page.addInitScript(
    ({ mac, history }) => {
      if (localStorage.getItem("bloop.devices") === null)
        localStorage.setItem("bloop.devices", JSON.stringify([mac]));
      if (localStorage.getItem("bloop.history") === null)
        localStorage.setItem("bloop.history", JSON.stringify(history));
    },
    { mac: MAC, history },
  );
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  return errors;
}

const past = (id: string, over: object) => ({
  id,
  at: Date.now() - 60_000,
  sending: true,
  device: MAC.id,
  name: MAC.name,
  names: ["a.jpg"],
  count: 1,
  total: 5,
  state: "Complete",
  ...over,
});

for (const [label, width, height] of [
  ["320", 320, 640],
  ["375", 375, 812],
  ["1280", 1280, 800],
] as const) {
  test(`an entry lists its files and route at ${label} width`, async ({
    page,
  }) => {
    await page.setViewportSize({ width, height });
    const long = "w".repeat(120) + ".jpg";
    const errors = await open(page, [
      past("multi", {
        names: ["<img src=x onerror=1>.jpg", long],
        count: 5,
        total: 12_000_000,
        route: "Relay",
      }),
      past("single", { id: "single", route: "Direct", names: ["solo.png"] }),
      past("plain", { names: ["plain.txt"] }),
    ]);
    const recent = page.getByRole("region", { name: "Recent" });

    // Folded until asked for, and drawn as text.
    const multi = recent.locator('[data-detail="multi"]');
    await expect(multi.getByRole("list")).toBeHidden();
    await multi.getByText("Details").click();
    const list = multi.getByRole("list", { name: /^Files in / });
    await expect(list.getByRole("listitem")).toHaveCount(2);
    await expect(list).toContainText("<img src=x onerror=1>.jpg");
    await expect(list.locator("img")).toHaveCount(0);
    await expect(multi).toContainText("and 3 more");
    await expect(multi).toContainText("5 files");
    await expect(multi.locator("[data-route]")).toHaveAttribute(
      "data-route",
      "Relay",
    );
    await expect(multi).toContainText("Through a relay");

    // A single file is not listed twice; its route still shows.
    const single = recent.locator('[data-detail="single"]');
    await single.getByText("Details").click();
    await expect(single.getByRole("list")).toHaveCount(0);
    await expect(single).toContainText("Direct connection");
    await expect(recent.getByText("solo.png")).toBeVisible();

    // An entry with neither has no fold.
    await expect(recent.locator('[data-detail="plain"]')).toHaveCount(0);

    expect(
      await page.evaluate(
        () => document.documentElement.scrollWidth > innerWidth,
      ),
    ).toBe(false);
    expect(errors).toEqual([]);
  });
}
