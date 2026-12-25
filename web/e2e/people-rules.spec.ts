// Offline rule checks for the desktop Friends & Devices list. No window opens;
// this proves which control each button sends and which switches are shown or
// locked. The core's own tests prove the trust rules themselves.
import { expect, test } from "@playwright/test";
import {
  DAY,
  EXPIRY_CHOICES,
  GIB,
  alertActions,
  badges,
  canPauseHold,
  holdLimits,
  mute,
  pauseHold,
  quotaChoices,
  remove,
  revoke,
  switches,
  toggle,
  type PermKey,
  type PersonRules,
} from "../../ui/people-rules.ts";

const none = {
  auto_accept: false,
  away_hold: false,
  message: false,
  interact: false,
  clipboard: false,
};
const ALL: [PermKey, string][] = [
  ["auto_accept", "auto-accept"],
  ["away_hold", "away-hold"],
  ["clipboard", "clipboard"],
  ["message", "message"],
  ["interact", "interact"],
];
const person = (over: Partial<PersonRules> = {}): PersonRules => ({
  offered: none,
  perms: none,
  effective: none,
  root_claim: null,
  hold_paused: false,
  muted: false,
  ...over,
});

test("a changed identity needs an explicit choice, and each choice is one change", () => {
  const root = { what: "root", person: "p1", name: "Alex", old: "aa", new: "bb" } as const;
  expect(alertActions(root)).toEqual({
    confirm: { do: "confirm-root", person: "p1" },
    reject: { do: "reject-root", person: "p1" },
  });
  const dev = { ...root, what: "device" } as const;
  expect(alertActions(dev)).toEqual({
    confirm: { do: "confirm-key", key: "bb" },
    reject: { do: "reject-key", key: "bb" },
  });
});

test("guests and known contacts are offered no hold or call switches", () => {
  const guest = person();
  expect(switches(guest, ALL)).toEqual([]);
  const known = person({ offered: { ...none, message: false } });
  expect(switches(known, ALL)).toEqual([]);
  expect(canPauseHold(guest)).toBe(false);
});

test("a trusted friend gets only the switches the tier offers", () => {
  const friend = person({
    offered: { ...none, away_hold: true, message: true, interact: true },
    perms: { ...none, away_hold: true },
    effective: { ...none, away_hold: true },
  });
  const shown = switches(friend, ALL);
  expect(shown.map((s) => s.perm)).toEqual(["away-hold", "message", "interact"]);
  expect(shown.find((s) => s.perm === "away-hold")?.on).toBe(true);
  expect(shown.find((s) => s.perm === "message")?.on).toBe(false);
  expect(shown.every((s) => !s.locked)).toBe(true);
  expect(canPauseHold(friend)).toBe(true);
});

test("every switch locks while an identity change is unresolved", () => {
  const friend = person({
    offered: { ...none, away_hold: true, message: true },
    perms: { ...none, away_hold: true },
    root_claim: "bb",
  });
  const shown = switches(friend, ALL);
  expect(shown.length).toBe(2);
  expect(shown.every((s) => s.locked)).toBe(true);
});

test("pause is offered only when holding is actually in effect", () => {
  // Allowed but not effective (e.g. tier or identity rules say no): no pause.
  const friend = person({ offered: { ...none, away_hold: true } });
  expect(canPauseHold(friend)).toBe(false);
});

test("hold space choices never exceed the global cap", () => {
  expect(quotaChoices(10 * GIB)).toEqual([GIB / 2, GIB, 2 * GIB, 5 * GIB, 10 * GIB]);
  expect(quotaChoices(2 * GIB)).toEqual([GIB / 2, GIB, 2 * GIB]);
  expect(quotaChoices(GIB / 4)).toEqual([]);
});

test("a switch sends one flip, and a locked switch sends nothing", () => {
  const friend = person({
    offered: { ...none, away_hold: true, message: true },
    perms: { ...none, away_hold: true },
  });
  const [hold, message] = switches(friend, ALL);
  expect(toggle("p1", hold)).toEqual({
    do: "permission",
    person: "p1",
    perm: "away-hold",
    on: false,
  });
  expect(toggle("p1", message)).toEqual({
    do: "permission",
    person: "p1",
    perm: "message",
    on: true,
  });
  const changed = switches({ ...friend, root_claim: "bb" }, ALL);
  expect(changed.map((s) => toggle("p1", s))).toEqual([null, null]);
});

test("mute, pause, revoke and remove are each one explicit change", () => {
  expect(mute("p1", false)).toEqual({ do: "mute", person: "p1", on: true });
  expect(mute("p1", true)).toEqual({ do: "mute", person: "p1", on: false });
  expect(pauseHold("p1", false)).toEqual({ do: "pause-hold", person: "p1", on: true });
  expect(pauseHold("p1", true)).toEqual({ do: "pause-hold", person: "p1", on: false });
  // Revoke targets one device key; remove targets the whole person.
  expect(revoke("dev-key")).toEqual({ do: "revoke", key: "dev-key" });
  expect(remove("p1")).toEqual({ do: "remove", person: "p1" });
});

test("changing one hold limit keeps the other", () => {
  const now = { quota: 2 * GIB, expiry_ms: 7 * DAY };
  expect(holdLimits("p1", now, { quota: GIB })).toEqual({
    do: "hold-limits",
    person: "p1",
    quota: GIB,
    expiry_ms: 7 * DAY,
  });
  expect(holdLimits("p1", now, { expiry_ms: DAY })).toEqual({
    do: "hold-limits",
    person: "p1",
    quota: 2 * GIB,
    expiry_ms: DAY,
  });
  // The default 7-day expiry is always a choice.
  expect(EXPIRY_CHOICES).toContain(7 * DAY);
});

test("status words show only what is actually in effect", () => {
  expect(badges(person())).toEqual([]);
  // Paused but holding not in effect: nothing to call paused.
  expect(badges(person({ hold_paused: true }))).toEqual([]);
  expect(
    badges(
      person({
        muted: true,
        hold_paused: true,
        effective: { ...none, away_hold: true },
        root_claim: "bb",
      }),
    ),
  ).toEqual(["Muted", "Holding paused", "Identity changed"]);
});
