// A history entry's file list, route and Person → Device label, mounted from
// mocked data with a mocked command layer like history-thread.spec.ts. No
// window, no Tauri: what each Show hands to the core is checked exactly.
import { expect, test } from "@playwright/test";
import { isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  FileList,
  listed,
  routeText,
  who,
  type ListedJob,
} from "../../ui/history-entry.tsx";
import type { Person } from "../../ui/people-view.tsx";

type El = { type: unknown; props: Record<string, any> };
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}

const AT = 1700000000123;
const job = (over: Partial<ListedJob> = {}): ListedJob => ({
  at: AT,
  sending: true,
  count: 2,
  state: "Complete",
  sources: ["/Users/me/Desktop/deck.key", "/Users/me/Desktop/photos"],
  received: [],
  ...over,
});

function mount(j: ListedJob) {
  const sent: [string, string][] = [];
  const tree = () => FileList({ job: j, act: (op, value) => sent.push([op, value]) });
  const buttons = () => all(tree()).filter((e) => e.type === "button");
  return {
    sent,
    tree,
    html: () => renderToStaticMarkup(tree() as any),
    buttons,
  };
}

test("a send lists what it picked, each with its own Show", () => {
  const m = mount(job());
  const html = m.html();
  expect(html).toContain("<summary>2 items sent</summary>");
  expect(html).toContain('title="/Users/me/Desktop/deck.key"');
  expect(html).toContain(">deck.key<");
  expect(html).toContain(">photos<");
  expect(html).toContain('aria-label="Show photos in folder"');
  expect(m.buttons()).toHaveLength(2);
  m.buttons()[1].props.onClick();
  m.buttons()[0].props.onClick();
  // Only the entry and a position go to the core, never a path.
  expect(m.sent).toEqual([
    ["reveal-file", JSON.stringify({ at: AT, i: 1 })],
    ["reveal-file", JSON.stringify({ at: AT, i: 0 })],
  ]);
  expect(m.sent.some(([, v]) => v.includes("/Users"))).toBe(false);
});

test("a receive lists where each file was saved, Windows paths too", () => {
  const m = mount(
    job({
      sending: false,
      count: 3,
      sources: ["/never/shown"],
      received: ["C:\\Users\\me\\Downloads\\a.jpg", "C:\\Users\\me\\Downloads\\b.jpg"],
    }),
  );
  const html = m.html();
  expect(html).toContain("<summary>2 of 3 files listed</summary>");
  expect(html).toContain(">a.jpg<");
  expect(html).not.toContain("/never/shown");
  m.buttons()[1].props.onClick();
  expect(m.sent).toEqual([["reveal-file", JSON.stringify({ at: AT, i: 1 })]]);
});

test("nothing is listed when there is nothing to reveal", () => {
  // Phone uploads and old entries have no paths.
  expect(mount(job({ sources: [] })).tree()).toBeNull();
  expect(mount(job({ sources: undefined })).tree()).toBeNull();
  // One received file already has Show in folder on the entry.
  expect(
    mount(job({ sending: false, count: 1, received: ["/d/a.txt"] })).tree(),
  ).toBeNull();
  // A quick note is not a transfer.
  expect(listed(job({ state: "Note" }))).toEqual([]);
  // One sent item still says so.
  expect(mount(job({ sources: ["/d/a.txt"] })).html()).toContain(
    "<summary>1 item sent</summary>",
  );
});

test("a file name is drawn as text, never as markup", () => {
  const html = mount(job({ sources: ['/d/<img src=x onerror="alert(1)">.png'] })).html();
  expect(html).not.toContain("<img");
  expect(html).toContain("&lt;img");
});

const person = (name: string, keys: string[]): Person =>
  ({
    id: `p-${name}`,
    name,
    devices: keys.map((key) => ({ key, name: key })),
  }) as unknown as Person;

test("an entry names the person and then the device", () => {
  const people = [person("Alex", ["mac", "phone"]), person("Studio", ["studio"])];
  expect(who("mac", "MacBook", people)).toBe("Alex · MacBook");
  expect(who("phone", "iPhone", people)).toBe("Alex · iPhone");
  // A person named like their only device is not said twice.
  expect(who("studio", "studio", people)).toBe("studio");
  // Unknown devices, no people yet, and a ticket nobody opened.
  expect(who("other", "Unknown device AB12", people)).toBe("Unknown device AB12");
  expect(who("mac", "MacBook", undefined)).toBe("MacBook");
  expect(who("", "Ticket", people)).toBe("Ticket");
  expect(who("mac", "MacBook", [person("  ", ["mac"])])).toBe("MacBook");
});

test("the route is shown only when the core named a real one", () => {
  expect(routeText("LAN")).toBe("LAN");
  expect(routeText("Direct")).toBe("Direct");
  expect(routeText("Encrypted relay")).toBe("Encrypted relay");
  // The owner's own relay is named apart from the shared public ones.
  expect(routeText("Personal relay")).toBe("Personal relay");
  expect(routeText(" Personal relay ")).toBe("Personal relay");
  expect(routeText("personal relay")).toBe("");
  expect(routeText("Connected")).toBe("");
  expect(routeText("")).toBe("");
  expect(routeText(undefined)).toBe("");
  expect(routeText("<b>x</b>")).toBe("");
});
