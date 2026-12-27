// The switches for optional parts of Bloop: only what the core offers, and
// never a part this window has no screen for.
import { expect, test } from "@playwright/test";
import { createElement, type ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { ModuleSwitches, moduleChange } from "../../ui/module-switches.tsx";

const html = (
  offered: string[] | undefined,
  chosen?: Record<string, boolean>,
) =>
  renderToStaticMarkup(
    createElement(ModuleSwitches, { offered, chosen, set: () => {} }),
  );

test("nothing is shown when nothing is offered, whatever was chosen", () => {
  const all = { message: true, interact: true, reach: true };
  expect(html(undefined, all)).toBe("");
  expect(html([], all)).toBe("");
});

test("parts without a screen are never shown, even if offered", () => {
  expect(html(["interact", "toString", "later"])).toBe("");
  expect(html(["interact", "message", "reach"]).match(/<input/g)).toHaveLength(
    2,
  );
});

test("a switch starts off and sends the state wanted", () => {
  expect(html(["message", "reach"])).not.toContain("checked");
  expect(html(["message"], { message: true })).toContain("checked");
  const sent: string[] = [];
  const set = (s: string) => sent.push(s);
  const rows = ModuleSwitches({ offered: ["message"], chosen: {}, set });
  const label = (rows[0] as ReactElement<any>).props.children[0];
  const input = label.props.children[1];
  input.props.onChange({ target: { checked: true } });
  expect(sent).toEqual([moduleChange("message", true)]);
  expect(JSON.parse(sent[0])).toEqual({ name: "message", on: true });
});
