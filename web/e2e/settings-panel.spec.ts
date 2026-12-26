// Away holding and relay in desktop Settings, rendered from mocked values.
// No window, no Tauri: settings-panel.tsx has no such dependency. Markup is
// checked with the server renderer; changes are checked by calling the same
// handlers the selectors use, so the exact value each one sends is recorded.
import { readFileSync, readdirSync } from "node:fs";
import { expect, test } from "@playwright/test";
import { createElement, isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  DEFAULT_TOTAL,
  DEFAULT_WAIT,
  HOLD_WAITS,
  HoldAndRelay,
  MAX_RELAY_ADDRESS,
  RELAY_CHOICE_HELP,
  RelayAccess,
  RelayChoice,
  relayProblem,
  relayToSave,
  TOTAL_CHOICES,
  relayAllowlist,
  holdTotal,
  holdWait,
  homeOf,
  relayDetail,
  relayText,
  totalChoices,
  totalText,
  waitText,
} from "../../ui/settings-panel.tsx";

const GIB = 2 ** 30;

type El = { type: unknown; props: Record<string, any> };
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}

type Props = Parameters<typeof HoldAndRelay>[0];
function mount(over: Partial<Props> = {}) {
  const waits: number[] = [];
  const totals: unknown[] = [];
  const props: Props = {
    holdAfter: undefined,
    total: DEFAULT_TOTAL,
    relays: [],
    offline: false,
    setWait: (s) => waits.push(s),
    setTotal: (a) => totals.push(a),
    ...over,
  };
  const selects = all(HoldAndRelay(props)).filter((e) => e.type === "select");
  const html = renderToStaticMarkup(createElement(HoldAndRelay, props));
  return { waits, totals, selects, html };
}

test("the hold wait offers the core's choices and defaults to one minute", () => {
  // The same list as the core's HOLD_AFTER_CHOICES.
  expect(HOLD_WAITS).toEqual([30, 60, 120, 300, 600]);
  expect(DEFAULT_WAIT).toBe(60);
  expect(holdWait(undefined)).toBe(60);
  expect(holdWait(0)).toBe(60);
  expect(holdWait(45)).toBe(60);
  expect(holdWait(300)).toBe(300);
  expect(waitText(30)).toBe("30 seconds");
  expect(waitText(60)).toBe("1 minute (default)");
  expect(waitText(120)).toBe("2 minutes");
  expect(waitText(600)).toBe("10 minutes");
});

test("the total hold space offers bounded choices and keeps a custom value visible", () => {
  expect(DEFAULT_TOTAL).toBe(10 * GIB);
  expect(TOTAL_CHOICES[0]).toBe(GIB);
  // Within the core's 1 GB to 1000 GB range.
  expect(Math.max(...TOTAL_CHOICES)).toBeLessThanOrEqual(1000 * GIB);
  expect(totalChoices(10 * GIB)).toEqual(TOTAL_CHOICES);
  const odd = totalChoices(3 * GIB);
  expect(odd).toContain(3 * GIB);
  expect(odd).toEqual([...odd].sort((a, b) => a - b));
  expect(totalText(10 * GIB)).toBe("10 GB (default)");
  expect(totalText(GIB)).toBe("1 GB");
  expect(totalText(1.5 * GIB)).toBe("1.5 GB");
  expect(holdTotal(5 * GIB)).toEqual({ do: "hold-total", total: 5 * GIB });
});

test("each selector sends exactly one change with the chosen value", () => {
  const m = mount({ holdAfter: 120 });
  expect(m.selects).toHaveLength(2);
  const [wait, total] = m.selects;
  expect(wait.props.value).toBe(120);
  expect(total.props.value).toBe(DEFAULT_TOTAL);
  wait.props.onChange({ target: { value: "300" } });
  total.props.onChange({ target: { value: String(2 * GIB) } });
  expect(m.waits).toEqual([300]);
  expect(m.totals).toEqual([{ do: "hold-total", total: 2 * GIB }]);
  expect(m.html).toContain("1 minute (default)");
  expect(m.html).toContain("10 GB (default)");
  expect(m.html).toContain("Manage devices");
});

test("an unknown stored wait shows the default, and no total hides its selector", () => {
  const m = mount({ holdAfter: 7, total: undefined });
  expect(m.selects).toHaveLength(1);
  expect(m.selects[0].props.value).toBe(60);
});

test("the relay line says what this build uses, never more", () => {
  expect(relayText([], false)).toBe("Public relay (slower)");
  expect(relayText(undefined, false)).toBe("Public relay (slower)");
  expect(relayText(["https://relay.example.org/"], false)).toBe(
    "Your relay · relay.example.org",
  );
  expect(relayText(["https://a.example.org/", "not a url"], false)).toBe(
    "Your relay · a.example.org",
  );
  expect(relayText(["https://a.example.org/"], true)).toContain("None");
  expect(relayDetail([], false)).toContain("hotspot");
  expect(relayDetail(["https://a.example.org/"], false)).toContain("cannot read");
  expect(relayDetail([], true)).toContain("Connection");

  const pub = mount({ relays: [] }).html;
  expect(pub).toContain("Public relay (slower)");
  const own = mount({ relays: ["https://relay.example.org/"] }).html;
  expect(own).toContain("Your relay · relay.example.org");
  expect(own).not.toContain("slower");
  // The own relay is the home now, but nothing promises it is always used:
  // the limits (allowlist, 0.4.2) are named.
  const detail = relayDetail(["https://a.example.org/"], false, "own");
  expect(detail).not.toMatch(/always/i);
  expect(detail).toContain("allowlist");
  expect(detail).toContain("0.4.2");
  // An unknown or missing home reads as the build's relay, same as before.
  expect(relayDetail(["https://a.example.org/"], false)).toBe(detail);
  expect(relayText(["https://a.example.org/"], false, "nonsense")).toBe(
    "Your relay · a.example.org",
  );
});

test("when the own relay was not reached, Settings says the public one is in use", () => {
  const own = ["https://relay.example.org/"];
  expect(homeOf("own")).toBe("own");
  expect(homeOf("fallback")).toBe("fallback");
  expect(homeOf("public")).toBe("public");
  expect(homeOf("none")).toBe("none");
  expect(homeOf("Own")).toBeUndefined();
  expect(homeOf(1)).toBeUndefined();
  expect(homeOf(undefined)).toBeUndefined();

  expect(relayText(own, false, "fallback")).toBe(
    "Public relay (slower) · relay.example.org not reached",
  );
  const detail = relayDetail(own, false, "fallback");
  expect(detail).toContain("could not reach your relay");
  // A relay lost while running moves this computer too; say so plainly.
  expect(detail).toContain("for a while since");
  // It goes back to your relay by itself; no restart is asked of anyone.
  expect(detail).toContain("goes back to it when no files are moving");
  expect(detail).not.toMatch(/restart/i);
  expect(detail).toContain("allowlist");
  expect(detail).toContain("cannot read");
  // Turning internet help off wins over any home.
  expect(relayText(own, true, "fallback")).toContain("None");
  expect(relayDetail(own, true, "fallback")).toContain("Connection");
  // Without an own relay, the home changes nothing.
  expect(relayText([], false, "fallback")).toBe("Public relay (slower)");

  const html = mount({ relays: own, home: "fallback" }).html;
  expect(html).toContain("relay.example.org not reached");
  expect(html).toContain("could not reach your relay");
  const fine = mount({ relays: own, home: "own" }).html;
  expect(fine).toContain("Your relay · relay.example.org");
  expect(fine).not.toContain("not reached");
});

const MAC = "a".repeat(64);
const PHONE = "0123456789abcdef".repeat(4);
const PC = "f".repeat(64);

test("the relay allowlist names this computer first, then every saved device", () => {
  const list = relayAllowlist({ id: MAC, name: "Studio Mac" }, [
    { id: PHONE, name: "My iPhone" },
    { id: PC, name: "" },
  ]);
  expect(list.split("\n")).toEqual([
    "[access]",
    "allowlist = [",
    `  "${MAC}", # This computer (Studio Mac)`,
    `  "${PHONE}", # My iPhone`,
    `  "${PC}", # Saved device`,
    "]",
  ]);
  expect(relayAllowlist({ id: MAC, name: "" }, undefined)).toContain(
    `"${MAC}", # This computer`,
  );
  expect(relayAllowlist(undefined, [])).toBe("");
});

test("the relay allowlist cannot be broken by a saved name or identity", () => {
  const list = relayAllowlist({ id: MAC, name: "Mac\n]\nallowlist = []" }, [
    // Repeated, in either case: listed once.
    { id: MAC.toUpperCase(), name: "again" },
    // Not an identity: a quote, a short id, spaces, an empty one.
    { id: `${"b".repeat(60)}"`, name: "quote" },
    { id: "abc", name: "short" },
    { id: `${"c".repeat(30)} ${"c".repeat(30)}`, name: "space" },
    { id: "", name: "empty" },
    { id: PHONE, name: `Phone\u2028# ${"x".repeat(100)}` },
  ]);
  const lines = list.split("\n");
  // Header, two devices, closing bracket: nothing injected.
  expect(lines).toHaveLength(5);
  expect(lines[2]).toBe(`  "${MAC}", # This computer (Mac ] allowlist = [])`);
  expect(lines[3].startsWith(`  "${PHONE}", # Phone # `)).toBe(true);
  expect(lines[3].length).toBeLessThan(140);
  expect(list).not.toContain("again");
  expect(list).not.toMatch(/quote|short|space|empty/);
  expect(lines.at(-1)).toBe("]");
});

test("the relay allowlist leaves out devices known to run an outdated release", () => {
  // Keys as the core's people view reports them (`outdated_keys`), in any case.
  const list = relayAllowlist(
    { id: MAC, name: "Studio Mac" },
    [
      { id: PHONE, name: "Old PC\n]" },
      { id: PC, name: "Laptop" },
    ],
    [PHONE.toUpperCase(), ` ${MAC} `],
  );
  expect(list.split("\n")).toEqual([
    "[access]",
    "allowlist = [",
    // This computer is never left out of its own list.
    `  "${MAC}", # This computer (Studio Mac)`,
    // A device whose release is unknown or current stays.
    `  "${PC}", # Laptop`,
    "]",
    // Named outside the array, without its identity, on one line.
    "# Left out until it updates Bloop: Old PC ]",
  ]);
  expect(list).not.toContain(PHONE);
  // Nothing outdated: the list is exactly as before.
  expect(relayAllowlist({ id: MAC, name: "Mac" }, [{ id: PC, name: "PC" }], [])).toBe(
    relayAllowlist({ id: MAC, name: "Mac" }, [{ id: PC, name: "PC" }]),
  );
});

test("Settings offers the allowlist only with a relay of its own", () => {
  const access = relayAllowlist({ id: MAC, name: "Mac" }, []);
  // No relay of its own, or no internet help: nothing to allow.
  expect(mount({ relays: [], access }).html).not.toContain("relay-access");
  expect(
    mount({ relays: ["https://relay.example.org/"], offline: true, access }).html,
  ).not.toContain("relay-access");
  // Nothing to list: nothing shown.
  expect(
    mount({ relays: ["https://relay.example.org/"], access: "" }).html,
  ).not.toContain("relay-access");

  const copies: string[] = [];
  const own = mount({
    relays: ["https://relay.example.org/"],
    access,
    copyAccess: (t) => copies.push(t),
  });
  expect(own.html).toContain('data-testid="relay-access"');
  expect(own.html).toContain("Who may use your relay");
  expect(own.html).toContain(MAC);
  expect(own.html).toContain("Copy list");

  // The button copies exactly the list shown, and nothing else happens.
  const buttons = all(
    RelayAccess({ list: access, copy: (t) => copies.push(t) }),
  ).filter((e) => e.type === "button");
  expect(buttons).toHaveLength(1);
  buttons[0].props.onClick();
  expect(copies).toEqual([access]);
  expect(
    renderToStaticMarkup(
      createElement(RelayAccess, { list: access, copied: true, copy: () => {} }),
    ),
  ).toContain("Copied");
  // Without a way to copy, the list is still shown to select by hand.
  const plain = renderToStaticMarkup(createElement(RelayAccess, { list: access }));
  expect(plain).toContain(MAC);
  expect(plain).not.toContain("<button");
});

test("a personal relay address is checked with the core's rules before saving", () => {
  // The core's limit, so the field and the core agree.
  expect(MAX_RELAY_ADDRESS).toBe(255);
  // Empty clears the choice; it is not a problem.
  expect(relayProblem("")).toBe("");
  expect(relayProblem("   ")).toBe("");
  expect(relayProblem("https://relay.example.org")).toBe("");
  expect(relayProblem(" HTTPS://relay.example.org/ ")).toBe("");
  // The same words the core uses for each refusal.
  expect(relayProblem("http://relay.example.org")).toBe(
    "Enter an address starting with https://",
  );
  expect(relayProblem("relay.example.org")).toBe(
    "Enter an address starting with https://",
  );
  expect(relayProblem("https://a.example.org,https://b.example.org")).toBe(
    "Enter one relay address",
  );
  expect(relayProblem("https://a.example.org https://b.example.org")).toBe(
    "Enter one relay address",
  );
  expect(relayProblem(`https://${"a".repeat(300)}.org`)).toBe(
    "That relay address is too long",
  );
  expect(relayProblem("https://")).toBe("That is not a relay address");

  // Only a usable change is sent, trimmed; clearing sends "".
  expect(relayToSave(" https://relay.example.org ", "")).toBe(
    "https://relay.example.org",
  );
  expect(relayToSave("https://relay.example.org/", "https://relay.example.org/")).toBeNull();
  expect(relayToSave("http://relay.example.org", "")).toBeNull();
  expect(relayToSave("", "https://relay.example.org/")).toBe("");
  expect(relayToSave("  ", "")).toBeNull();
});

test("Settings offers one relay field, and only with internet help on", () => {
  const saved: string[] = [];
  const setRelay = (a: string) => saved.push(a);
  // Without a way to save, or offline, there is no field.
  expect(mount({}).html).not.toContain("relay-choice");
  expect(mount({ setRelay, offline: true }).html).not.toContain("relay-choice");

  const fresh = mount({ setRelay }).html;
  expect(fresh.match(/data-testid="relay-choice"/g)).toHaveLength(1);
  expect(fresh).toContain('aria-label="Your relay address"');
  expect(fresh).toContain('type="url"');
  expect(fresh).toContain("https://relay.example.org");
  // Nothing typed yet: Save waits, and there is nothing to clear.
  expect(fresh).toMatch(/<button type="submit" disabled="">Save relay<\/button>/);
  expect(fresh).not.toContain(">Clear<");
  // The help names the order, the fallback, and that no secret is stored.
  expect(fresh).toContain(RELAY_CHOICE_HELP);
  expect(RELAY_CHOICE_HELP).toContain("public relays only if it cannot be reached");
  expect(RELAY_CHOICE_HELP).toContain("allowlist");
  expect(RELAY_CHOICE_HELP).toContain("no password is stored");

  const chosen = "https://relay.example.org/";
  const set = mount({ setRelay, chosen, relays: [chosen], home: "own" }).html;
  expect(set).toContain(`value="${chosen}"`);
  expect(set).toContain("Your relay · relay.example.org");
  expect(set).toContain(">Clear<");

  // Clear sends exactly "", and nothing else happens.
  const clear = all(RelayChoice({ chosen, save: setRelay })).find(
    (e) => e.type === "button" && e.props.type === "button",
  );
  expect(clear).toBeTruthy();
  clear!.props.onClick();
  expect(saved).toEqual([""]);
  // The relay that could not be reached still offers the field to fix it.
  const lost = mount({ setRelay, chosen, relays: [chosen], home: "fallback" }).html;
  expect(lost).toContain("relay.example.org not reached");
  expect(lost).toContain("relay-choice");
});

test("Settings offers nothing that this version does not have", () => {
  const ui = new URL("../../ui/", import.meta.url);
  for (const file of readdirSync(ui).filter((f) => /\.tsx?$/.test(f))) {
    const source = readFileSync(new URL(file, ui), "utf8");
    expect(source, file).not.toMatch(
      /Bloop (Message|Interact|Reach)|Share clipboard|not in this version/,
    );
  }
});

test("the window can reach every operation the desktop answers", () => {
  const ui = new URL("../../ui/", import.meta.url);
  const all = readdirSync(ui)
    .filter((f) => /\.tsx?$/.test(f) && f !== "ops.ts")
    .map((f) => readFileSync(new URL(f, ui), "utf8"))
    .join("\n");
  const ops = readFileSync(new URL("ops.ts", ui), "utf8").match(/"[a-z-]+"/g)!;
  expect(ops.length).toBeGreaterThan(50);
  expect(ops.filter((op) => !all.includes(op))).toEqual([]);
});
