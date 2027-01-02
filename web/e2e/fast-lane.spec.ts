// The key for a fast lane in desktop Settings. No window, no Tauri.
import { expect, test } from "@playwright/test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { FastLane, keyProblem } from "../../ui/fast-lane.tsx";

const show = (on: boolean) =>
  renderToStaticMarkup(
    createElement(FastLane, { on, save: async () => {}, open: () => {} }),
  );

test("asks for a key once and never shows it again", () => {
  const off = show(false);
  expect(off).toContain('aria-label="Key ID"');
  expect(off).toContain('type="password"');
  expect(off).toContain("How to get a key");
  const on = show(true);
  expect(on).toContain("Remove key");
  expect(on).not.toContain("<input");
});

test("says what a fast lane does without the words of networks", () => {
  // "Relay" is the name of the setting above it.
  for (const html of [show(true), show(false)]) {
    expect(html).toContain("It stays encrypted");
    expect(html).not.toMatch(/\b(peer|endpoint|node|ticket)\b/i);
    expect(html).not.toMatch(/TURN|NAT/);
  }
});

test("notices what can't be a key", () => {
  const [id, secret] = ["2b9c5ee75e3a45f034f2a9d688661035", "k1".repeat(40)];
  expect(keyProblem(` ${id} `, ` ${secret}\n`)).toBe("");
  expect(keyProblem("", "")).toBe("");
  expect(keyProblem("short", secret)).not.toBe("");
  expect(keyProblem(id, "short")).not.toBe("");
  expect(keyProblem(`${id}/..`, secret)).not.toBe("");
});
