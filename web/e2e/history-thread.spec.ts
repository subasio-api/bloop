// A history entry's reply thread and the quick note form, mounted from mocked
// data with a mocked command layer, like desktop-cards.spec.ts. No window, no
// Tauri: history-thread.tsx takes the drafts and the command sender as props,
// so what Reply and Send note hand to the core is checked exactly.
import { expect, test } from "@playwright/test";
import { isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  QuickNote,
  REPLIES,
  REPLY_MAX,
  Thread,
  canReply,
  type Reply,
  type ThreadJob,
} from "../../ui/history-thread.tsx";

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

const ID = "a".repeat(64);
const job = (over: Partial<ThreadJob> = {}): ThreadJob => ({
  at: 1700000000123,
  peer: "peer-a",
  state: "Complete",
  transfer: ID,
  replies: [],
  ...over,
});

/** Mounts a thread and keeps its draft like the window does. */
function mountThread(j: ThreadJob, sending = false) {
  const sent: [string, string][] = [];
  let draft = "";
  const tree = () =>
    Thread({
      job: j,
      who: "Alex Mac",
      draft,
      edit: (t) => (draft = t),
      sending,
      act: (op, value) => sent.push([op, value]),
    });
  const els = () => all(tree());
  const find = (type: string) => els().find((e) => e.type === type);
  return {
    sent,
    html: () => renderToStaticMarkup(tree() as any),
    type: (t: string) => find("input")!.props.onChange({ currentTarget: { value: t } }),
    button: () => find("button"),
    submit: () => find("form")!.props.onSubmit({ preventDefault() {} }),
  };
}

test("a reply sends the entry's time and the trimmed text, once", () => {
  const m = mountThread(job());
  expect(m.html()).toContain('aria-label="Reply to Alex Mac"');
  expect(m.button()!.props.disabled).toBe(true);
  m.submit();
  expect(m.sent).toEqual([]);

  m.type("  Got it, thanks  ");
  expect(m.button()!.props.disabled).toBe(false);
  m.submit();
  expect(m.sent).toEqual([
    ["reply", JSON.stringify({ at: 1700000000123, text: "Got it, thanks" })],
  ]);
});

test("the thread shows both sides in order, the other side by name", () => {
  const replies: Reply[] = [
    { at: 1, mine: false, text: "Missing slide 4" },
    { at: 2, mine: true, text: "Sent it again" },
  ];
  const html = mountThread(job({ replies })).html();
  expect(html).toContain('aria-label="Replies with Alex Mac"');
  const them = html.indexOf("Missing slide 4");
  const me = html.indexOf("Sent it again");
  expect(them).toBeGreaterThan(-1);
  expect(me).toBeGreaterThan(them);
  expect(html).toMatch(/<li><small>Alex Mac<\/small><p class="message">Missing slide 4/);
  expect(html).toMatch(/<li class="mine"><small>You<\/small><p class="message">Sent it again/);
});

test("a peer's reply is drawn as text, never as markup", () => {
  const html = mountThread(
    job({ replies: [{ at: 1, mine: false, text: '<img src=x onerror="alert(1)">' }] }),
  ).html();
  expect(html).not.toContain("<img");
  expect(html).toContain("&lt;img src=x");
});

test("a reply that is too long is held back and says why", () => {
  const m = mountThread(job());
  m.type("x".repeat(REPLY_MAX + 1));
  expect(m.button()!.props.disabled).toBe(true);
  expect(m.html()).toContain(`Keep it under ${REPLY_MAX} characters.`);
  m.submit();
  expect(m.sent).toEqual([]);
  m.type("x".repeat(REPLY_MAX));
  m.submit();
  expect(m.sent).toHaveLength(1);
});

test("while a reply is on its way the button waits", () => {
  const m = mountThread(job(), true);
  m.type("ok");
  expect(m.button()!.props.disabled).toBe(true);
  expect(text(m.button()!.props.children)).toBe("Sending");
  m.submit();
  expect(m.sent).toEqual([]);
});

test("only transfers with another Bloop computer can be replied to", () => {
  expect(canReply(job())).toBe(true);
  // Phone uploads and older entries carry no transfer id.
  expect(canReply(job({ transfer: "" }))).toBe(false);
  expect(canReply(job({ transfer: undefined }))).toBe(false);
  expect(canReply(job({ transfer: ID.toUpperCase() }))).toBe(false);
  // A ticket nobody opened has no other side.
  expect(canReply(job({ peer: "" }))).toBe(false);
  // A quick note is not a transfer.
  expect(canReply(job({ state: "Note" }))).toBe(false);
  const full = Array.from({ length: REPLIES }, (_, i) => ({ at: i, mine: false, text: "hi" }));
  expect(canReply(job({ replies: full }))).toBe(false);
  const html = mountThread(job({ replies: full })).html();
  expect(html).not.toContain("<form");
  expect(html).toContain("This thread is full.");
  expect(mountThread(job({ transfer: "" })).html()).not.toContain("<form");
});

/** Mounts the quick note form and keeps its choice and draft like the window. */
function mountNote(devices = [
  { id: "peer-a", name: "Alex Mac" },
  { id: "peer-b", name: "Studio" },
]) {
  const sent: [string, string][] = [];
  let to = "";
  let draft = "";
  const tree = () =>
    QuickNote({
      devices,
      to,
      pick: (id) => (to = id),
      draft,
      edit: (t) => (draft = t),
      sending: false,
      act: (op, value) => sent.push([op, value]),
    });
  const els = () => all(tree());
  const find = (type: string) => els().find((e) => e.type === type);
  return {
    sent,
    tree,
    html: () => renderToStaticMarkup(tree() as any),
    pick: (id: string) => find("select")!.props.onChange({ currentTarget: { value: id } }),
    type: (t: string) => find("input")!.props.onChange({ currentTarget: { value: t } }),
    button: () => find("button"),
    submit: () => find("form")!.props.onSubmit({ preventDefault() {} }),
  };
}

test("a quick note needs a saved computer and some text", () => {
  const m = mountNote();
  expect(m.html()).toContain("Alex Mac");
  m.type("Leaving in 5");
  expect(m.button()!.props.disabled).toBe(true);
  m.submit();
  expect(m.sent).toEqual([]);
  m.pick("peer-b");
  expect(m.button()!.props.disabled).toBe(false);
  m.submit();
  expect(m.sent).toEqual([
    ["quick-note", JSON.stringify({ id: "peer-b", text: "Leaving in 5" })],
  ]);
});

test("a quick note never goes to a computer that is not listed", () => {
  const m = mountNote();
  m.pick("someone-else");
  m.type("hi");
  expect(m.button()!.props.disabled).toBe(true);
  m.submit();
  expect(m.sent).toEqual([]);
  // With nothing saved there is no form at all.
  expect(mountNote([]).tree()).toBeNull();
});
