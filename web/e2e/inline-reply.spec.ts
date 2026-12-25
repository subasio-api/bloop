// The inline Reply field on incoming request cards and held cards, mounted
// from mocked data with a mocked command layer, like desktop-cards.spec.ts.
// What Reply hands to the core is checked exactly.
import { expect, test } from "@playwright/test";
import { isValidElement, type ReactNode } from "react";
import {
  HeldCard,
  RequestCard,
  type HeldView,
  type RequestJob,
} from "../../ui/request-cards.tsx";
import { REPLY_MAX, ReplyBox, type InlineReply } from "../../ui/history-thread.tsx";

type El = { type: unknown; props: Record<string, any> };
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}

const ID = "b".repeat(64);
const request = (over: Partial<RequestJob> = {}): RequestJob => ({
  id: "job-1",
  peer: "peer-a",
  count: 1,
  total: 3000,
  programs: 0,
  message: "",
  error: "",
  transfer: ID,
  files: [["deck.key", 3000]],
  ...over,
});
const bundle = (over: Partial<HeldView> = {}): HeldView => ({
  id: "held-1",
  peer: "peer-a",
  message: "",
  transfer: ID,
  total: 3000,
  count: 1,
  files: [{ entry: 0, name: "deck.key", size: 3000 }],
  ...over,
});

/** A reply field that keeps its draft like the window does. */
function field(sending = false, text = "") {
  const sent: [string, string][] = [];
  let draft = text;
  const reply = (): InlineReply => ({
    draft,
    edit: (t) => (draft = t),
    sending,
    act: (op, value) => sent.push([op, value]),
  });
  return { sent, reply, type: (t: string) => (draft = t) };
}
const box = (f: ReturnType<typeof field>, over: Partial<{ peer: string; transfer: string }> = {}) =>
  ReplyBox({ peer: "peer-a", transfer: ID, who: "Alex Mac", reply: f.reply(), ...over });
const parts = (node: ReactNode) => {
  const els = all(node);
  return {
    form: els.find((e) => e.type === "form"),
    input: els.find((e) => e.type === "input"),
    button: els.find((e) => e.type === "button"),
  };
};

test("a reply names the other computer and the transfer, not a history time", () => {
  const f = field();
  f.type("  Got it, thanks ");
  const { form, input, button } = parts(box(f));
  expect(input!.props["aria-label"]).toBe("Reply to Alex Mac about this transfer");
  expect(button!.props.disabled).toBe(false);
  form!.props.onSubmit({ preventDefault() {} });
  expect(f.sent).toEqual([
    ["reply", JSON.stringify({ peer: "peer-a", transfer: ID, text: "Got it, thanks" })],
  ]);
});

test("nothing is sent for an empty, too long or in-flight reply", () => {
  for (const [sending, text] of [
    [false, "   "],
    [false, "x".repeat(REPLY_MAX + 1)],
    [true, "Got it"],
  ] as const) {
    const f = field(sending, text);
    const { form, button } = parts(box(f));
    expect(button!.props.disabled).toBe(true);
    form!.props.onSubmit({ preventDefault() {} });
    expect(f.sent).toEqual([]);
  }
  expect(parts(box(field(false, "x".repeat(REPLY_MAX)))).button!.props.disabled).toBe(false);
});

test("no field without a reply handler, a peer or a valid transfer id", () => {
  const f = field();
  expect(ReplyBox({ peer: "peer-a", transfer: ID, who: "A" })).toBeNull();
  expect(box(f, { peer: "" })).toBeNull();
  expect(box(f, { transfer: "" })).toBeNull();
  expect(box(f, { transfer: "../history" })).toBeNull();
  expect(box(f)).not.toBeNull();
});

test("request and held cards carry the reply field only when given one", () => {
  const f = field();
  const find = (node: ReactNode) => all(node).find((e) => e.type === ReplyBox);
  const req = RequestCard({
    job: request(),
    who: "Alex Mac",
    canBlock: true,
    off: [],
    toggle: () => {},
    act: () => {},
    reply: f.reply(),
  });
  expect(find(req)?.props).toMatchObject({ peer: "peer-a", transfer: ID });
  const held = HeldCard({
    held: bundle(),
    who: "Alex Mac",
    when: "Today, 9:41",
    off: [],
    toggle: () => {},
    act: () => {},
    reply: f.reply(),
  });
  expect(find(held)?.props).toMatchObject({ peer: "peer-a", transfer: ID });
  // Without a handler the field renders nothing.
  const plain = RequestCard({
    job: request(),
    who: "Alex Mac",
    canBlock: true,
    off: [],
    toggle: () => {},
    act: () => {},
  });
  expect(find(plain)?.props.reply).toBeUndefined();
});
