// Renders the desktop Friends & Devices list from a mocked snapshot. No window,
// no Tauri: people-view.tsx has no such dependency. Markup is checked with the
// server renderer; clicks are checked by walking the same element tree and
// calling the handlers, so the exact change each button sends is recorded.
import { expect, test } from "@playwright/test";
import { createElement, isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  People,
  ago,
  reachText,
  type PeopleView,
  type Perms,
  type Person,
} from "../../ui/people-view.tsx";

const off: Perms = {
  auto_accept: false,
  away_hold: false,
};
const GIB = 2 ** 30;
const DAY = 24 * 60 * 60 * 1000;
const person = (over: Partial<Person> = {}): Person => ({
  id: "p1",
  name: "Alex",
  color: "#445",
  notes: "",
  root: null,
  root_claim: null,
  tier: "trusted",
  perms: { ...off, away_hold: true },
  effective: { ...off, away_hold: true },
  offered: { ...off, away_hold: true },
  muted: false,
  hold_paused: false,
  hold_quota: 2 * GIB,
  hold_expiry_ms: 7 * DAY,
  devices: [
    {
      key: "aabbccddeeff00112233",
      name: "Alex MacBook",
      kind: "computer",
      caps: ["0.5.0"],
      reach: "online",
      last_seen: 0,
      replaces: null,
    },
  ],
  last_seen: 0,
  ...over,
});
const view = (people: Person[], alerts: PeopleView["alerts"] = []): PeopleView => ({
  people,
  alerts,
  hold_total: 10 * GIB,
});

type El = { type: unknown; props: Record<string, any> };
/** Every element in the tree, depth first. Function components are not expanded. */
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}
const text = (node: ReactNode): string =>
  Array.isArray(node)
    ? node.map(text).join("")
    : isValidElement(node)
      ? text((node.props as any).children)
      : typeof node === "string" || typeof node === "number"
        ? String(node)
        : "";

function mount(v: PeopleView) {
  const sent: Record<string, unknown>[] = [];
  const change = async (a: Record<string, unknown>) => {
    sent.push(a);
    return true;
  };
  const tree = People({ view: v, change });
  const els = all(tree);
  const button = (label: string) => {
    const b = els.find((e) => e.type === "button" && text(e.props.children) === label);
    if (!b) throw new Error(`no button ${label}`);
    return b;
  };
  const checkbox = (label: string) => {
    const l = els.find((e) => e.type === "label" && text(e.props.children) === label);
    const i = l && all(l.props.children).find((e) => e.type === "input");
    if (!i) throw new Error(`no switch ${label}`);
    return i;
  };
  const html = renderToStaticMarkup(createElement(People, { view: v, change }));
  return { sent, button, checkbox, html, els };
}

test("a root key change shows a banner, locks switches and sends nothing until chosen", async () => {
  const p = person({ root_claim: "ffeeddccbbaa99887766" });
  const m = mount(
    view([p], [
      {
        what: "root",
        person: "p1",
        name: "Alex",
        old: "aabbccddeeff00112233",
        new: "ffeeddccbbaa99887766",
      },
    ]),
  );
  expect(m.html).toContain('role="alert"');
  expect(m.html).toContain("Alex’s identity changed");
  expect(m.html).toContain("AABB CCDD EEFF 0011");
  expect(m.html).toContain("FFEE DDCC BBAA 9988");
  expect(m.html).toContain("Identity changed");
  expect(m.sent).toEqual([]);

  // Every switch is disabled and flipping it sends nothing.
  for (const label of ["Hold files while I’m away"]) {
    const box = m.checkbox(label);
    expect(box.props.disabled).toBe(true);
    box.props.onChange();
  }
  expect(m.sent).toEqual([]);

  m.button("It’s the same person").props.onClick();
  m.button("Keep the old identity").props.onClick();
  expect(m.sent).toEqual([
    { do: "confirm-root", person: "p1" },
    { do: "reject-root", person: "p1" },
  ]);
});

test("a new device key is not trusted and is offered no move or separate", async () => {
  const p = person({
    devices: [
      ...person().devices,
      {
        key: "0123456789abcdef0000",
        name: "Alex MacBook",
        kind: "computer",
        caps: [],
        reach: "unknown",
        last_seen: 0,
        replaces: "aabbccddeeff00112233",
      },
    ],
  });
  const m = mount(
    view([p], [
      {
        what: "device",
        person: "p1",
        name: "Alex",
        old: "aabbccddeeff00112233",
        new: "0123456789abcdef0000",
      },
    ]),
  );
  expect(m.html).toContain("New key, not trusted yet");
  expect(m.html).toContain("gets no trust until you confirm");
  m.button("It’s the same device").props.onClick();
  m.button("It’s someone else").props.onClick();
  expect(m.sent).toEqual([
    { do: "confirm-key", key: "0123456789abcdef0000" },
    { do: "reject-key", key: "0123456789abcdef0000" },
  ]);
  // Only the old, unreplaced device can be separated.
  expect(m.els.filter((e) => e.type === "button" && text(e.props.children) === "Separate")).toHaveLength(1);
});

test("a device below the supported release gets a notice and nothing else changes", async () => {
  const note =
    "Alex MacBook: This device runs Bloop 0.4.1. Update it to 0.4.2 or newer to send and receive with it. Its saved files and history are untouched.";
  const m = mount(view([person({ outdated: [note] })]));
  expect(m.html).toContain('role="status"');
  expect(m.html).toContain("runs Bloop 0.4.1");
  expect(m.html).toContain("saved files and history are untouched");
  expect(m.sent).toEqual([]);
  const plain = mount(view([person()]));
  expect(plain.html).not.toContain("runs Bloop");
});

test("unlocked switches send one flip; tiers offer only what they allow", async () => {
  const m = mount(view([person()]));
  expect(m.html).not.toContain("Accept files automatically");
  expect(m.html).not.toContain("Share clipboard");
  const hold = m.checkbox("Hold files while I’m away");
  expect(hold.props.disabled).toBe(false);
  expect(hold.props.checked).toBe(true);
  hold.props.onChange();
  expect(m.sent).toEqual([
    { do: "permission", person: "p1", perm: "away-hold", on: false },
  ]);
});

test("features that are not in this version have no switch", () => {
  // The core still names them, so that settings survive.
  const all = {
    auto_accept: true,
    away_hold: true,
    message: true,
    interact: true,
    clipboard: true,
  };
  const m = mount(view([person({ tier: "own", offered: all, perms: all })]));
  const boxes = m.els.filter(
    (e) => e.type === "input" && e.props.type === "checkbox",
  );
  expect(boxes).toHaveLength(2);
  expect(m.html).not.toContain("clipboard");
  expect(m.html).not.toContain("Bloop Message");
  expect(m.html).not.toContain("Bloop Interact");
});

test("Mute, Pause holding, Revoke and Remove each send one change", async () => {
  const m = mount(view([person()]));
  m.button("Mute").props.onClick();
  m.button("Pause holding").props.onClick();
  m.button("Revoke").props.onClick();
  m.button("Remove Alex").props.onClick();
  expect(m.sent).toEqual([
    { do: "mute", person: "p1", on: true },
    { do: "pause-hold", person: "p1", on: true },
    { do: "revoke", key: "aabbccddeeff00112233" },
    { do: "remove", person: "p1" },
  ]);
});

test("muted and paused people show status words and the opposite buttons", async () => {
  const m = mount(view([person({ muted: true, hold_paused: true })]));
  expect(m.html).toContain("Muted");
  expect(m.html).toContain("Holding paused");
  m.button("Unmute").props.onClick();
  m.button("Resume holding").props.onClick();
  expect(m.sent).toEqual([
    { do: "mute", person: "p1", on: false },
    { do: "pause-hold", person: "p1", on: false },
  ]);
});

test("people without away-hold get no pause button or hold limits", async () => {
  const guest = person({
    tier: "guest",
    perms: off,
    effective: off,
    offered: off,
  });
  const m = mount(view([guest]));
  expect(m.html).toContain("One-time guest");
  expect(m.html).not.toContain("Pause holding");
  expect(m.html).not.toContain("held files");
  expect(m.html).not.toContain('type="checkbox"');
});

test("last-seen text reads plainly and never goes negative", () => {
  const now = 10 * DAY;
  expect(ago(now, now)).toBe("just now");
  expect(ago(now + 5000, now)).toBe("just now");
  expect(ago(now - 59_000, now)).toBe("just now");
  expect(ago(now - 60_000, now)).toBe("1 minute ago");
  expect(ago(now - 3 * 60 * 60_000, now)).toBe("3 hours ago");
  expect(ago(now - 2 * DAY - 1, now)).toBe("2 days ago");

  const d = { last_seen: now - 5 * 60_000 };
  expect(reachText(d, { state: "Reachable", route: "Direct" }, now)).toBe(
    "Reachable now · Direct",
  );
  expect(reachText(d, { state: "Reachable", route: "" }, now)).toBe("Reachable now");
  expect(reachText(d, { state: "Unreachable", route: "" }, now)).toBe(
    "Not reachable · Last seen 5 minutes ago",
  );
  // A check in progress does not flicker the row; the stored time is shown.
  expect(reachText(d, { state: "Checking", route: "" }, now)).toBe(
    "Last seen 5 minutes ago",
  );
  expect(reachText({ last_seen: 0 }, undefined, now)).toBe("Not seen yet");
});

test("each device row shows live reachability or when it was last seen", async () => {
  const now = 20 * DAY;
  const p = person({
    devices: [
      { ...person().devices[0], last_seen: now - DAY },
      {
        key: "99887766554433221100",
        name: "Alex iPhone",
        kind: "phone",
        caps: ["pwa"],
        reach: "offline",
        last_seen: now - 3 * DAY,
        replaces: null,
      },
    ],
  });
  const sent: Record<string, unknown>[] = [];
  const html = renderToStaticMarkup(
    createElement(People, {
      view: view([p]),
      change: async (a) => {
        sent.push(a);
        return true;
      },
      presence: {
        aabbccddeeff00112233: { state: "Reachable", route: "Encrypted relay" },
        "99887766554433221100": { state: "Unreachable", route: "" },
      },
      now,
    }),
  );
  // The shared public relay is the slow fallback, and says so calmly.
  expect(html).toContain("Reachable now · Relay (slower)");
  expect(html).not.toContain("Encrypted relay");
  expect(html).toContain("Not reachable · Last seen 3 days ago");
  // Reachability is display only: rendering changes nothing and unlocks nothing.
  expect(sent).toEqual([]);
  expect(html).not.toContain("Accept files automatically");
});

test("an empty list says so and shows no banner", async () => {
  const m = mount(view([]));
  expect(m.html).toContain("Nobody saved yet");
  expect(m.html).not.toContain('role="alert"');
});
