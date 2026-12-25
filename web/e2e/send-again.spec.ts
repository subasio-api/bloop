// "Send again" with a choice of computer, mounted from mocked data with a
// mocked command layer like history-thread.spec.ts. No window, no Tauri.
import { expect, test } from "@playwright/test";
import { isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  SendAgain,
  againValue,
  canSendAgain,
  missingNotice,
  type AgainJob,
} from "../../ui/send-again.tsx";

type El = { type: unknown; props: Record<string, any> };
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}

const job = (over: Partial<AgainJob> = {}): AgainJob => ({
  at: 1700000000123,
  peer: "peer-a",
  sending: true,
  sources: ["/Users/me/slides.key"],
  ...over,
});
const devices = [
  { id: "peer-a", name: "Alex · MacBook" },
  { id: "peer-b", name: "Sam · Desktop" },
];

function mount(j: AgainJob, busy = false) {
  const sent: string[] = [];
  const tree = () =>
    SendAgain({ job: j, devices, busy, send: (v) => sent.push(v) });
  const els = () => all(tree());
  return {
    sent,
    els,
    html: () => renderToStaticMarkup(tree() as any),
    button: () => els().find((e) => e.type === "button"),
    select: () => els().find((e) => e.type === "select"),
  };
}

test("the plain button sends to the computer it first went to", () => {
  const m = mount(job());
  m.button()!.props.onClick();
  expect(m.sent).toEqual([JSON.stringify({ at: 1700000000123 })]);
});

test("the picker offers the other saved computers, never the original", () => {
  const html = mount(job()).html();
  expect(html).toContain('aria-label="Send again to"');
  expect(html).toContain("Sam · Desktop");
  expect(html).not.toContain("Alex · MacBook");
});

test("choosing another computer sends the entry's time and its id", () => {
  const m = mount(job());
  m.select()!.props.onChange({ currentTarget: { value: "peer-b" } });
  expect(m.sent).toEqual([JSON.stringify({ at: 1700000000123, to: "peer-b" })]);
  m.select()!.props.onChange({ currentTarget: { value: "" } });
  expect(m.sent).toHaveLength(1);
});

test("nothing is offered for received entries or entries without files", () => {
  expect(mount(job({ sending: false })).html()).toBe("");
  expect(mount(job({ sources: [] })).html()).toBe("");
  expect(mount(job({ sources: undefined })).html()).toBe("");
  expect(mount(job({ peer: "" })).html()).toBe("");
  expect(canSendAgain(job())).toBe(true);
});

test("both controls wait while a send again is under way", () => {
  const m = mount(job(), true);
  expect(m.button()!.props.disabled).toBe(true);
  expect(m.select()!.props.disabled).toBe(true);
});

test("a reloaded entry with missing files names them and still sends the rest", async () => {
  // As after a restart: the entry comes from saved history, two files are gone.
  const m = mount(job({ sources: ["/a/kept.key", "/a/gone.png", "/a/moved.pdf"] }));
  expect(canSendAgain(job({ sources: ["/a/kept.key", "/a/gone.png"] }))).toBe(true);
  // The core reports what it left behind; the send itself still went out.
  const reply = { missing: ["gone.png", "moved.pdf"] };
  m.button()!.props.onClick();
  expect(m.sent).toEqual([JSON.stringify({ at: 1700000000123 })]);
  expect(missingNotice(reply.missing)).toBe(
    "Sent without gone.png, moved.pdf: moved or deleted.",
  );
});

test("no notice when every file was still in place", () => {
  expect(missingNotice([])).toBe("");
  expect(missingNotice(undefined)).toBe("");
});

test("with no other saved computer there is only the plain button", () => {
  const only = SendAgain({
    job: job(),
    devices: [devices[0]],
    busy: false,
    send: () => {},
  });
  expect(all(only).some((e) => e.type === "select")).toBe(false);
  expect(againValue(5)).toBe('{"at":5}');
});
