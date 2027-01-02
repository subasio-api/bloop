// Groups between two real phone engines, each with its own encrypted store. The
// lists are really signed: crates/protocol/src/group.rs makes and checks them.
// How a computer makes and changes a group is tested in crates/transfer-core.
import { readFileSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";
import { call, two } from "./engines";

/* eslint-disable @typescript-eslint/no-explicit-any */
const [first, second] = JSON.parse(
  readFileSync("crates/protocol/tests/group-lists.json", "utf8"),
);
const KEY: string = first.group;
const CAM = "ed4928c628d1c2c6eae90338905995612959273a5c63f93636c14614ac8737d1";
/** The same list, as an engine hands it to the store. */
const list = (l: any, me: string, ada: string, ben?: string) => ({
  group: l.group,
  me,
  name: l === first ? "Trip" : "Trip 2",
  people: [
    { name: "Ada", since: 1, devices: [ada] },
    ...(ben ? [{ name: "Ben", since: 1, devices: [ben] }] : []),
    { name: "Cam", since: 1, devices: [CAM] },
  ],
  kept: { turn: l.turn, list: l.list, signature: l.signature },
});
const lines = async (page: Page, id = KEY) =>
  (await call(page, "list", id)).map((m: any) => m.text);
const states = async (page: Page) =>
  Object.fromEntries(
    (await call(page, "list", KEY))
      .at(-1)
      .to.map((d: any) => [d.device, d.state]),
  );

test("a group comes with its first message, and everybody answers in it", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "join", list(first, ida, ida, idb));
  await call(a, "write", KEY, "Hi all");
  expect(await call(a, "hand", idb)).toBe("done");
  expect(await lines(b)).toEqual(["added you to this group", "Hi all"]);
  expect(await call(b, "groups")).toMatchObject([
    {
      key: KEY,
      name: "Trip",
      here: true,
      mine: false,
      unread: 2,
      people: [
        { name: "Ada", maker: true, me: false },
        { name: "Ben", me: true },
        { name: "Cam" },
      ],
    },
  ]);
  // With each by itself: one has it, the other is waited for.
  expect(await states(a)).toEqual({ [idb]: "delivered", [CAM]: "waiting" });
  // Nothing of it is in what is said between the two alone.
  expect(await lines(b, ida)).toEqual([]);

  const hi = (await call(b, "list", KEY)).at(-1);
  await call(b, "alter", KEY, hi.seq, { do: "react", emoji: "👍", on: true });
  await call(b, "write", KEY, "Hello", hi.id);
  expect(await call(b, "hand", ida)).toBe("done");
  const at = await call(a, "list", KEY);
  expect(at.at(-2).reactions).toEqual([{ emoji: "👍", by: [idb] }]);
  expect(at.at(-1)).toMatchObject({
    mine: false,
    author: idb,
    text: "Hello",
    quote: { mine: true, text: "Hi all" },
  });
  // Edited, it changes where it is, and goes as it is now where it is not.
  await call(a, "alter", KEY, at.at(-2).seq, { do: "edit", text: "Hi both" });
  expect(await call(a, "hand", idb)).toBe("done");
  expect(await lines(b)).toEqual([
    "added you to this group",
    "Hi both",
    "Hello",
  ]);
});

test("who is not in a group any more is told so, and who left says it", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "join", list(first, ida, ida, idb));
  await call(a, "write", KEY, "One");
  await call(a, "hand", idb);
  await call(a, "write", KEY, "Not for Ben any more");
  await call(a, "join", list(second, ida, ida));
  expect(await lines(a)).toEqual([
    "added you to this group",
    "One",
    "Not for Ben any more",
    "named the group Trip 2",
    "removed Ben",
  ]);
  expect(await call(a, "hand", idb)).toBe("done");
  expect(await lines(b)).toEqual(["added you to this group", "One"]);
  await call(b, "write", KEY, "Still here?");
  expect(await call(b, "hand", ida)).toBe("done");
  expect((await states(b))[ida]).toBe("out");
  expect(await lines(a)).not.toContain("Still here?");
});

test("leaving is told to the others, and nothing comes after", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "join", list(first, ida, ida, idb));
  await call(a, "write", KEY, "One");
  await call(a, "hand", idb);
  await call(b, "leave", KEY);
  expect(await call(b, "hand", ida)).toBe("done");
  expect((await call(a, "list", KEY)).at(-1)).toMatchObject({
    author: idb,
    news: true,
    text: "left",
  });
  const [there] = await call(a, "groups");
  expect(there.people.map((p: any) => p.left)).toEqual([false, true, false]);
  await call(a, "write", KEY, "Two");
  expect(await states(a)).toEqual({ [CAM]: "waiting" });
  await expect(call(b, "write", KEY, "Three")).rejects.toThrow(/no longer in/);
});

test("nobody is put in a group by somebody who may not write here", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser, [true, false]);
  await call(a, "join", list(first, ida, ida, idb));
  await call(a, "write", KEY, "Hi all");
  expect(await call(a, "hand", idb)).toBe("refused");
  expect(await call(b, "groups")).toEqual([]);
  expect((await states(a))[idb]).toBe("waiting");
});

test("those who only share a group write there, and nowhere else", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "join", list(first, ida, ida, idb));
  await call(b, "join", list(first, idb, ida, idb));
  // From here on neither is saved with the other.
  await call(a, "link", idb, false, false);
  await call(b, "link", ida, false, false);
  await call(a, "write", idb, "Just for you");
  await call(a, "write", KEY, "For all");
  expect(await call(a, "hand", idb)).toBe("done");
  expect((await lines(b)).at(-1)).toBe("For all");
  expect(await lines(b, ida)).toEqual([]);
  expect((await call(a, "list", idb))[0].to[0].state).toBe("waiting");
  // A file from a stranger is not even asked about.
  await call(a, "send", "out-1", idb, "a.txt", [1, 2, 3]);
  await new Promise((ok) => setTimeout(ok, 1500));
  expect(
    (await call(b, "told")).filter((c: any) => c.state === "Request"),
  ).toEqual([]);
});
