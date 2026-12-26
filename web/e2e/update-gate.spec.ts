// The required-update screen in the desktop window, rendered from mocked
// updater status. No window, no Tauri: update-gate.tsx has no such
// dependency. Markup is checked with the server renderer; buttons are
// checked by calling the same handlers they use.
import { expect, test } from "@playwright/test";
import { createElement, isValidElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  UpdateGate,
  UpdateReady,
  actionLabel,
  blocksWorkspace,
  gateText,
  installWait,
  percent,
  type UpdateOp,
  type UpdateStatus,
} from "../../ui/update-gate.tsx";

type El = { type: unknown; props: Record<string, any> };
function all(node: ReactNode, out: El[] = []): El[] {
  if (Array.isArray(node)) node.forEach((n) => all(n, out));
  else if (isValidElement(node)) {
    out.push(node as unknown as El);
    all((node.props as any).children, out);
  }
  return out;
}

const status = (over: Partial<UpdateStatus> = {}): UpdateStatus => ({
  phase: "ready",
  version: "0.5.0",
  required: true,
  done: 0,
  total: 0,
  error: "",
  ...over,
});

type Props = Parameters<typeof UpdateGate>[0];
function mount(over: Partial<Props> = {}) {
  const ops: UpdateOp[] = [];
  const props: Props = {
    update: status(),
    transfers: 0,
    sharing: false,
    busy: false,
    act: (op) => ops.push(op),
    ...over,
  };
  const tree = UpdateGate(props);
  const buttons = all(tree).filter((e) => e.type === "button");
  const html = renderToStaticMarkup(createElement(UpdateGate, props));
  return { ops, buttons, html };
}

test("a required update replaces the workspace in every phase", () => {
  expect(blocksWorkspace(undefined)).toBe(false);
  expect(blocksWorkspace(status({ required: false }))).toBe(false);
  for (const phase of [
    "idle",
    "checking",
    "downloading",
    "ready",
    "installing",
    "failed",
  ] as const) {
    expect(blocksWorkspace(status({ phase }))).toBe(true);
    // The gate itself offers only update actions, never send or pair.
    const labels = mount({ update: status({ phase }) })
      .buttons.map((b) => String(b.props.children))
      .join(" ");
    expect(labels).not.toMatch(/send|pair|phone|share/i);
  }
});

test("no screen without a verified required update", () => {
  expect(mount({ update: undefined }).html).toBe("");
  // An optional update never blocks, whatever its phase.
  for (const phase of ["ready", "downloading", "failed"] as const)
    expect(mount({ update: status({ phase, required: false }) }).html).toBe(
      "",
    );
});

test("a required update blocks with no way to dismiss it", () => {
  const { html, buttons, ops } = mount();
  expect(html).toContain('role="alertdialog"');
  expect(html).toContain('aria-modal="true"');
  expect(html).toContain("Update to Bloop 0.5.0 to keep using Bloop");
  expect(html).toContain("can no longer send or pair");
  // Local data is promised to stay.
  expect(html).toContain("held transfers, history and devices stay");
  const labels = buttons.map((b) => b.props.children);
  expect(labels).toEqual(["Update and restart", "Download from GitHub"]);
  expect(labels.join(" ")).not.toMatch(/dismiss|later|skip|close/i);
  buttons.forEach((b) => b.props.onClick());
  expect(ops).toEqual(["update-install", "update-manual"]);
});

test("installing waits for running transfers and phone sharing", () => {
  expect(installWait(0, false)).toBe("");
  expect(installWait(1, false)).toContain("1 transfer to finish");
  expect(installWait(3, true)).toContain("3 transfers to finish");
  expect(installWait(0, true)).toBe("Stop phone sharing to update.");

  const busy = mount({ transfers: 2 });
  expect(busy.html).toContain("Waiting for 2 transfers to finish");
  expect(busy.html).toContain("Nothing is interrupted");
  const install = busy.buttons.find(
    (b) => b.props.children === "Update and restart",
  )!;
  expect(install.props.disabled).toBe(true);
  // Downloading by hand stays possible.
  const manual = busy.buttons.find(
    (b) => b.props.children === "Download from GitHub",
  )!;
  expect(manual.props.disabled).toBe(false);

  const sharing = mount({ sharing: true });
  expect(sharing.html).toContain("Stop phone sharing to update.");
  expect(sharing.buttons[0].props.disabled).toBe(true);

  // While an operation is on its way nothing can be pressed twice.
  expect(mount({ busy: true }).buttons.every((b) => b.props.disabled)).toBe(
    true,
  );
});

test("download progress is shown and bounded", () => {
  expect(percent({ done: 0, total: 0 })).toBeNull();
  expect(percent({ done: 50, total: 200 })).toBe(25);
  expect(percent({ done: 300, total: 200 })).toBe(100);
  const { html, buttons } = mount({
    update: status({ phase: "downloading", done: 1, total: 4 }),
  });
  expect(html).toContain("Downloading Bloop 0.5.0 · 25%");
  expect(html).toContain('<progress max="100" value="25"');
  expect(buttons).toEqual([]);
  const unknown = mount({ update: status({ phase: "downloading" }) });
  expect(unknown.html).toContain("Downloading Bloop 0.5.0…");
  expect(unknown.html).not.toContain("<progress");
});

test("a failed update offers retry and a manual download, never a way around", () => {
  const error =
    "The update did not install. Your files, history and devices are unchanged. Try again, or download Bloop from GitHub.";
  const { html, buttons, ops } = mount({
    update: status({ phase: "failed", error }),
  });
  expect(html).toContain("The update did not finish");
  expect(html).toContain("unchanged");
  expect(buttons.map((b) => b.props.children)).toEqual([
    "Try again",
    "Download from GitHub",
  ]);
  buttons.forEach((b) => b.props.onClick());
  expect(ops).toEqual(["update-check", "update-manual"]);
  // A refused operation is said on the screen itself.
  expect(
    mount({ error: "Wait for 1 transfer to finish, then update." }).html,
  ).toContain('role="alert"');
});

test("installing and checking show no buttons", () => {
  expect(mount({ update: status({ phase: "installing" }) }).buttons).toEqual(
    [],
  );
  expect(
    mount({ update: status({ phase: "installing" }) }).html,
  ).toContain("Installing Bloop 0.5.0");
  expect(mount({ update: status({ phase: "checking" }) }).buttons).toEqual(
    [],
  );
  expect(gateText(status({ version: "" })).title).toContain("A new Bloop");
  expect(actionLabel("update-check")).toBe("Try again");
});

test("an optional update stays a calm line that installs on Quit", () => {
  const ops: UpdateOp[] = [];
  const props = {
    update: status({ required: false, version: "0.5.1" }),
    busy: false,
    act: (op: UpdateOp) => ops.push(op),
  };
  const html = renderToStaticMarkup(createElement(UpdateReady, props));
  expect(html).toContain("Bloop 0.5.1 is ready. It installs when you quit Bloop.");
  all(UpdateReady(props))
    .filter((e) => e.type === "button")
    .forEach((b) => b.props.onClick());
  expect(ops).toEqual(["update-install"]);
  // A required one is the full screen instead, and idle shows nothing.
  expect(
    renderToStaticMarkup(
      createElement(UpdateReady, { ...props, update: status() }),
    ),
  ).toBe("");
  expect(
    renderToStaticMarkup(
      createElement(UpdateReady, {
        ...props,
        update: status({ required: false, phase: "idle" }),
      }),
    ),
  ).toBe("");
});
