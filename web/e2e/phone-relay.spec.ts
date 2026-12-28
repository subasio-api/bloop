// The phone tells the owner's own relay apart from a shared public one, the
// way the desktop does: a personal relay reads as ready and is named, only
// the public relay is called slow. Plain functions, so no page or engine.
import { expect, test } from "@playwright/test";
import { status } from "../flow.ts";
import {
  describe,
  load,
  presence,
  routeOf,
  routeWords,
  type Route,
} from "../history.ts";

test("a transfer on the personal relay is named, not called slow", () => {
  const r = { sending: true, device: "MacBook", state: "Sending" };
  const moving = { total: 100e6, done: 40e6, speed: 2e6 };
  expect(status({ ...r, ...moving, direct: false, personal: true })).toBe(
    "Sending · personal relay · 30 s left",
  );
  // The public relay, or an engine that never says which relay: slow, as before.
  expect(status({ ...r, ...moving, direct: false, personal: false })).toBe(
    "Sending · slow connection · 30 s left",
  );
  expect(status({ ...r, ...moving, direct: false })).toBe(
    "Sending · slow connection · 30 s left",
  );
  // A direct path never mentions a relay, whatever `personal` says.
  expect(status({ ...r, ...moving, direct: true, personal: true })).toBe(
    "Sending · 30 s left",
  );
  expect(
    status({
      ...r,
      state: "Receiving",
      sending: false,
      direct: false,
      personal: true,
    }),
  ).toBe("Receiving · personal relay");
});

test("history keeps which relay carried a transfer", () => {
  expect(routeOf(false, true)).toBe("Personal relay");
  expect(routeOf(false, false)).toBe("Relay");
  expect(routeOf(false)).toBe("Relay");
  expect(routeOf(true, true)).toBe("Direct");
  expect(routeOf(undefined, true)).toBeUndefined();

  const words = (["Direct", "Personal relay", "Relay"] as Route[]).map(
    routeWords,
  );
  expect(words).toEqual([
    "Direct connection",
    "Through your personal relay",
    "Through a relay",
  ]);

  const mac = { id: "mac", name: "MacBook" };
  const t = { id: "t1", state: "Complete", sending: true, total: 5 };
  const entry = describe(t, mac, ["a.jpg"], 1, { route: "Personal relay" })!;
  expect(entry.route).toBe("Personal relay");
  // Survives a reload; a route this version does not know is dropped.
  const [kept, odd] = load([
    entry,
    { ...entry, id: "t2", route: "Carrier pigeon" },
  ]);
  expect(kept.route).toBe("Personal relay");
  expect(odd.id).toBe("t2");
  expect(odd.route).toBeUndefined();
});

test("a computer reached through the personal relay counts as online", () => {
  const at = (s: string) => presence({ device: "mac" }, ["mac"], () => s);
  expect(at("Personal relay")).toEqual({ label: "Online", ok: true });
  expect(at("Relay")).toEqual({ label: "Online", ok: true });
  expect(at("Away")).toEqual({ label: "Offline", ok: false });
});

test("the phone screen names the personal relay and keeps it out of the slow wording", async () => {
  const { existsSync, readFileSync } = await import("node:fs");
  const { resolve } = await import("node:path");
  // Works whether the runner starts in the repo root or in web/.
  const read = (name: string) => {
    const file = [`web/${name}`, name]
      .map((p) => resolve(process.cwd(), p))
      .find((p) => existsSync(p));
    expect(file, `web/${name} not found`).toBeTruthy();
    return readFileSync(file!, "utf8");
  };
  const main = read("main.tsx");
  expect(read("sections.tsx")).toContain(
    '"Personal relay": "Ready · through your personal relay"',
  );
  expect(main).toContain("routeOf(t.direct, t.personal)");
});
