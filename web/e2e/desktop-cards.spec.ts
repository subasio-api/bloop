// The desktop request card and the "Ready to accept" held card, mounted from
// mocked data with a mocked command layer. No window, no Tauri: request-cards.tsx
// takes the ticks and the command sender as props. A small harness keeps the
// ticks the way the window does, re-renders after each click and records every
// command, so what "Accept chosen" and "Save chosen" send is checked exactly.
import { expect, test } from "@playwright/test";
import { createElement, isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  HeldCard,
  Preview,
  RequestCard,
  type HeldView,
  type RequestJob,
} from "../../ui/request-cards.tsx";

type El = { type: unknown; props: Record<string, any> };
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

const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";
const png = { type: "image/png", data: PNG };

/** Mounts a card and keeps its ticks like the window: a list of unticked positions. */
function harness(render: (p: { off: number[]; toggle: (k: number) => void; act: any }) => ReactNode) {
  const sent: [string, string][] = [];
  let off: number[] = [];
  const act = (op: string, value: string) => {
    sent.push([op, value]);
  };
  const toggle = (k: number) => {
    off = off.includes(k) ? off.filter((x) => x !== k) : [...off, k];
  };
  const tree = () => render({ off, toggle, act });
  const els = () => all(tree());
  const box = (name: string) => {
    const label = els().find(
      (e) => e.type === "label" && text(e.props.children) === name,
    );
    const input = label && all(label.props.children).find((e) => e.type === "input");
    if (!input) throw new Error(`no checkbox ${name}`);
    return input;
  };
  const button = (name: string) => {
    const b = els().find((e) => e.type === "button" && text(e.props.children) === name);
    if (!b) throw new Error(`no button ${name}`);
    return b;
  };
  return {
    sent,
    els,
    box,
    button,
    html: () => renderToStaticMarkup(tree() as any),
    /** Clicks a checkbox the way the browser would: one change event. */
    tick: (name: string) => box(name).props.onChange(),
  };
}

const request = (over: Partial<RequestJob> = {}): RequestJob => ({
  id: "j1",
  peer: "peer-a",
  count: 3,
  total: 3000,
  programs: 0,
  message: "",
  error: "",
  files: [
    ["red.jpg", 1000],
    ["notes.txt", 500],
    ["blue.jpg", 1500],
  ],
  previews: { 0: png, 2: png },
  ...over,
});
const mountRequest = (job: RequestJob, canBlock = true) =>
  harness((p) => RequestCard({ job, who: "Alex Mac", canBlock, ...p }));

const heldBundle = (over: Partial<HeldView> = {}): HeldView => ({
  id: "h1",
  peer: "peer-a",
  message: "",
  total: 3000,
  count: 3,
  // Entries are positions in the whole transfer, not in this list.
  files: [
    { entry: 0, name: "red.jpg", size: 1000, thumb: png },
    { entry: 1, name: "notes.txt", size: 500 },
    { entry: 4, name: "blue.jpg", size: 1500, thumb: png },
  ],
  ...over,
});
const mountHeld = (held: HeldView) =>
  harness((p) => HeldCard({ held, who: "Alex Mac", when: "Today, 9:41", ...p }));

test("request card draws a preview beside only the file that has one", () => {
  const m = mountRequest(request());
  const previews = m.els().filter((e) => e.type === Preview);
  expect(previews.map((e) => !!e.props.t)).toEqual([true, false, true]);
  const html = m.html();
  expect(html.match(/<img /g)).toHaveLength(2);
  expect(html).toContain(`src="data:image/png;base64,${PNG}"`);
  expect(html).toContain("Alex Mac wants to send you 3 files");
  expect(m.sent).toEqual([]);
});

test("Accept sends one plain accept; Decline and Block name their own request", () => {
  const m = mountRequest(request());
  m.button("Accept").props.onClick();
  m.button("Decline").props.onClick();
  m.button("Block").props.onClick();
  expect(m.sent).toEqual([
    ["accept", "j1"],
    ["decline", "j1"],
    ["block", "peer-a"],
  ]);
  expect(mountRequest(request(), false).html()).not.toContain("Block");
});

test("Accept chosen sends only the ticked positions and never the unticked one", () => {
  const m = mountRequest(request());
  m.tick("red.jpg");
  expect(m.box("red.jpg").props.checked).toBe(false);
  expect(m.box("notes.txt").props.checked).toBe(true);
  expect(m.html()).toContain("2 files chosen");
  expect(m.html()).toContain("The others are never downloaded.");
  m.button("Accept chosen").props.onClick();
  expect(m.sent).toEqual([["accept-only", JSON.stringify({ id: "j1", only: [1, 2] })]]);

  // Ticking it again goes back to the plain accept.
  m.tick("red.jpg");
  expect(m.button("Accept").props.disabled).toBe(false);
  m.button("Accept").props.onClick();
  expect(m.sent.at(-1)).toEqual(["accept", "j1"]);
});

test("with nothing ticked Accept is disabled and says why", () => {
  const m = mountRequest(request());
  for (const n of ["red.jpg", "notes.txt", "blue.jpg"]) m.tick(n);
  expect(m.button("Accept chosen").props.disabled).toBe(true);
  expect(m.html()).toContain("No files chosen. Tick at least one to accept.");
});

test("a single file or a partial list offers no choice and keeps its preview", () => {
  const one = mountRequest(request({ count: 1, files: [["red.jpg", 3000]], previews: { 0: png } }));
  expect(one.html()).not.toContain('type="checkbox"');
  expect(one.html()).toContain("<img ");
  // 3 of 5 listed: choosing needs every file in view, so it is all or nothing.
  const partial = mountRequest(request({ count: 5 }));
  expect(partial.html()).not.toContain('type="checkbox"');
  expect(partial.html()).toContain("and 2 more");
  partial.button("Accept").props.onClick();
  expect(partial.sent).toEqual([["accept", "j1"]]);
});

test("a preview of an unchecked type is not drawn", () => {
  expect(renderToStaticMarkup(createElement(Preview, { t: { type: "image/svg+xml", data: PNG } }))).toBe("");
  expect(renderToStaticMarkup(createElement(Preview, { t: { type: "text/html", data: PNG } }))).toBe("");
  expect(renderToStaticMarkup(createElement(Preview, {}))).toBe("");
  for (const type of ["image/jpeg", "image/png", "image/webp"]) {
    expect(renderToStaticMarkup(createElement(Preview, { t: { type, data: PNG } }))).toContain(
      `src="data:${type};base64,`,
    );
  }
});

test("held card shows previews and Save sends everything when nothing is unticked", () => {
  const m = mountHeld(heldBundle());
  const html = m.html();
  expect(html.match(/<img /g)).toHaveLength(2);
  expect(html).toContain("Held Today, 9:41");
  m.button("Save").props.onClick();
  m.button("Discard").props.onClick();
  expect(m.sent).toEqual([
    ["unpack-held", JSON.stringify({ id: "h1", only: null })],
    ["discard-held", "h1"],
  ]);
});

test("Save chosen sends the entry numbers of the ticked files only", () => {
  const m = mountHeld(heldBundle());
  m.tick("notes.txt");
  expect(m.html()).toContain("2 files chosen");
  expect(m.html()).toContain("The others are deleted unopened.");
  m.button("Save chosen").props.onClick();
  // Entry 4, not list position 2: the core keys the unpack on the entry.
  expect(m.sent).toEqual([["unpack-held", JSON.stringify({ id: "h1", only: [0, 4] })]]);

  m.tick("red.jpg");
  m.tick("blue.jpg");
  expect(m.button("Save chosen").props.disabled).toBe(true);
  expect(m.html()).toContain("No files chosen. Tick at least one, or discard.");
});

test("a held bundle that is only partly listed is saved whole", () => {
  const m = mountHeld(heldBundle({ count: 600 }));
  expect(m.html()).not.toContain('type="checkbox"');
  expect(m.html()).toContain("and 597 more");
  m.button("Save").props.onClick();
  expect(m.sent).toEqual([["unpack-held", JSON.stringify({ id: "h1", only: null })]]);
});
