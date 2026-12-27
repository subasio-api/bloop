// What is said about a message: never more than the core knows.
import { expect, test } from "@playwright/test";
import {
  linked,
  overDetail,
  unknownText,
  personToMessage,
  standing,
  type Delivery,
} from "../../ui/message-rules.ts";

const DAY = 24 * 60 * 60 * 1000;
const to = (
  state: Delivery["state"],
  why: Delivery["why"] = "away",
): Delivery => ({ device: "d", state, why, expires: 3 * DAY });
const says = (...d: Delivery[]) => standing(d, "Maya", 0);

test("only what was confirmed is called delivered", () => {
  for (const s of ["waiting", "noting", "expired", "unsure"] as const)
    expect(says(to(s)).text).not.toMatch(/^(Delivered|Read)/);
  expect(says(to("waiting")).text).toBe("Waiting for Maya · Expires in 3 days");
  expect(says(to("delivered")).text).toBe("Delivered");
  expect(says(to("noted")).text).toBe("Delivered as a note");
  expect(says(to("read")).text).toBe("Read");
  expect(says(to("expired"))).toMatchObject({ again: true });
  expect(says(to("unsure"))).toMatchObject({ again: true });
  // Nothing known about it is not a delivery.
  expect(says().text).toMatch(/^Not delivered/);
});

test("one of several devices is enough, and a reason beats being away", () => {
  expect(says(to("waiting"), to("delivered")).text).toBe("Delivered");
  expect(says(to("expired"), to("waiting")).text).toMatch(/^Waiting for Maya/);
  expect(says(to("waiting"), to("waiting", "off")).text).toContain(
    "Maya has messages off",
  );
  for (const why of ["refused", "too-long", "too-old", "off"] as const)
    expect(says(to("waiting", why)).text).toMatch(/^Waiting\. .*Maya/);
});

test("files are matched to their own transfer, the live one first", () => {
  const f = {
    transfer: "t",
    to: "maya",
    here: true,
    name: "a",
    count: 1,
    total: 1,
    preview: null,
  };
  const m = { mine: true, author: "me", files: f } as any;
  const j = (over: object) =>
    ({ transfer: "t", peer: "maya", sending: true, at: 1, ...over }) as any;
  const old = j({ state: "Failed", at: 1 });
  const newer = j({ state: "Complete", at: 2 });
  expect(linked(m, f, [], [], [newer, old])).toMatchObject({ job: { at: 2 } });
  const live = j({ state: "Transferring" });
  expect(linked(m, f, [old, live], [], [old]).is).toBe("moving");
  // Someone else's, or the other way round, is not this one.
  for (const other of [{ peer: "sam" }, { sending: false }, { transfer: "u" }])
    expect(linked(m, f, [j({ state: "Paused", ...other })], [], []).is).toBe(
      "unknown",
    );
  const theirs = { ...m, mine: false, author: "maya" };
  expect(linked(theirs, { ...f, here: false }, [], [], []).is).toBe(
    "elsewhere",
  );
  const held = { transfer: "t", peer: "maya" } as any;
  expect(linked(theirs, f, [], [held], []).is).toBe("held");
});

test("no words from the inside, and no button without permission", () => {
  expect(overDetail({ error: "peer went away" } as any)).toBeUndefined();
  expect(overDetail({ error: "The disk is full." } as any)).toBe(
    "The disk is full.",
  );
  const p = (message: boolean, replaces: string | null) =>
    [{ effective: { message }, devices: [{ key: "k", replaces }] }] as any;
  expect(personToMessage(p(true, null), "k")).toBeTruthy();
  expect(personToMessage(p(false, null), "k")).toBeUndefined();
  // A key that changed is not trusted until someone says so.
  expect(personToMessage(p(true, "old"), "k")).toBeUndefined();
  expect(personToMessage(undefined, "k")).toBeUndefined();
});

test("a message that arrived does not vouch for its files", () => {
  // History is off or was cleared, so only the message is known about.
  expect(unknownText([to("delivered")], "Maya", 0)).toBe(
    "The message arrived. How the files went is no longer known here.",
  );
  expect(unknownText([to("read")], "Maya", 0)).not.toMatch(/^Read/);
  expect(unknownText([to("waiting")], "Maya", 0)).toMatch(/^Waiting for Maya/);
  // Without history an ended transfer is still known until Bloop restarts.
  const f = { transfer: "t", to: "maya", here: false } as any;
  const over = { transfer: "t", peer: "maya", sending: true, at: 1 };
  expect(
    linked(
      { mine: true } as any,
      f,
      [{ ...over, state: "Canceled" } as any],
      [],
      [],
    ).is,
  ).toBe("over");
});
