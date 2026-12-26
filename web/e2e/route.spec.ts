// Route wording and the slow-relay hint, as the desktop shows them. Plain
// functions, so no window or Tauri is needed.
import { expect, test } from "@playwright/test";
import {
  HINT_BYTES,
  SLOW_HINT,
  routeLabel,
  slowRouteHint,
  slowPhoneHint,
  type RouteJob,
} from "../../ui/route.ts";
import { routeText } from "../../ui/history-entry.tsx";

const job = (over: Partial<RouteJob> = {}): RouteJob => ({
  route: "Encrypted relay",
  state: "Transferring",
  total: 1_000_000_000,
  done: 0,
  ...over,
});

test("the public relay reads as slower; every other route is unchanged", () => {
  expect(routeLabel("Encrypted relay")).toBe("Relay (slower)");
  expect(routeLabel(" Encrypted relay ")).toBe("Relay (slower)");
  expect(routeLabel("Personal relay")).toBe("Personal relay");
  expect(routeLabel("Direct")).toBe("Direct");
  expect(routeLabel("LAN")).toBe("LAN");
  expect(routeLabel("Connected")).toBe("Connected");
  expect(routeLabel("")).toBe("");
  expect(routeLabel(undefined)).toBe("");
  // History keeps the stored name and only the shown text changes, so older
  // entries that said "Encrypted relay" read the same way as new ones.
  expect(routeLabel(routeText("Encrypted relay"))).toBe("Relay (slower)");
  expect(routeLabel(routeText("Something else"))).toBe("");
});

test("a large transfer on the public relay suggests the same network", () => {
  expect(slowRouteHint(job())).toBe(SLOW_HINT);
  expect(SLOW_HINT).toContain("same Wi-Fi");
  expect(SLOW_HINT).toContain("hotspot");
  expect(slowRouteHint(job({ state: "Awaiting acceptance" }))).toBe(SLOW_HINT);
  // Exactly the threshold still left to move still gets the hint.
  expect(slowRouteHint(job({ total: HINT_BYTES, done: 0 }))).toBe(SLOW_HINT);
});

test("fast paths, small or nearly done transfers and idle states stay quiet", () => {
  for (const route of ["Personal relay", "Direct", "LAN", "", undefined])
    expect(slowRouteHint(job({ route }))).toBe("");
  expect(slowRouteHint(job({ total: HINT_BYTES - 1 }))).toBe("");
  expect(
    slowRouteHint(
      job({ total: 1_000_000_000, done: 1_000_000_000 - HINT_BYTES + 1 }),
    ),
  ).toBe("");
  for (const state of ["Paused", "Queued", "Complete", "Failed", "Held"])
    expect(slowRouteHint(job({ state }))).toBe("");
});

test("the phone says so too, only while much is left on the shared relay", () => {
  const t = { state: "Receiving", direct: false, total: HINT_BYTES, done: 0 };
  expect(slowPhoneHint(t)).toBe(SLOW_HINT);
  expect(slowPhoneHint({ ...t, state: "Sending" })).toBe(SLOW_HINT);
  for (const other of [
    { direct: true },
    { direct: undefined },
    { personal: true },
    { state: "Complete" },
    { done: 1 },
  ])
    expect(slowPhoneHint({ ...t, ...other })).toBe("");
});
