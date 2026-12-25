// When held files are deleted unreviewed, as the desktop "Ready to accept" card
// states it. The text comes from pure helpers, so no window is needed.
import { expect, test } from "@playwright/test";
import { renderToStaticMarkup } from "react-dom/server";
import { HeldCard, type HeldView } from "../../ui/request-cards.tsx";
import {
  DAY,
  expiryText,
  heldExpiresAt,
} from "../../ui/people-rules.ts";

const HOUR = 60 * 60 * 1000;
const bundle: HeldView = {
  id: "h1",
  peer: "peer-a",
  message: "",
  total: 1000,
  count: 1,
  files: [{ entry: 0, name: "a.txt", size: 1000 }],
};
const draw = (expires?: string) =>
  renderToStaticMarkup(
    HeldCard({
      held: bundle,
      who: "Alex Mac",
      when: "Today, 9:41",
      expires,
      off: [],
      toggle: () => {},
      act: () => {},
    }) as never,
  );

test("expiry uses the person's limit, or the sender's sooner hint", () => {
  expect(heldExpiresAt(1000, undefined, 3 * DAY)).toBe(1000 + 3 * DAY);
  expect(heldExpiresAt(1000, 0, 3 * DAY)).toBe(1000 + 3 * DAY);
  expect(heldExpiresAt(1000, DAY, 3 * DAY)).toBe(1000 + DAY);
  // A hint can shorten the wait but never extend it.
  expect(heldExpiresAt(1000, 30 * DAY, 3 * DAY)).toBe(1000 + 3 * DAY);
  // An unlisted device gets the 7-day default.
  expect(heldExpiresAt(1000, undefined, undefined)).toBe(1000 + 7 * DAY);
});

test("expiry text counts hours, then days, and never goes negative", () => {
  const now = 10_000_000;
  expect(expiryText(now - 5, now)).toBe("Expires soon");
  expect(expiryText(now + 30 * 60 * 1000, now)).toBe("Expires within the hour");
  expect(expiryText(now + HOUR + 1, now)).toBe("Expires in 2 hours");
  expect(expiryText(now + 47 * HOUR, now)).toBe("Expires in 47 hours");
  expect(expiryText(now + 6 * DAY - 1, now)).toBe("Expires in 6 days");
  expect(expiryText(now + 7 * DAY, now)).toBe("Expires in 7 days");
});

test("the held card states the expiry only when it is known", () => {
  expect(draw("Expires in 6 days")).toContain(
    "saving is instant. Expires in 6 days.",
  );
  expect(draw()).not.toContain("Expires");
});
