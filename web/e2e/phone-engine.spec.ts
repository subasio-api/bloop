// Two real phone engines, each with its own encrypted store, in two separate
// browsers on this computer. The check carries the packets of their direct
// channel, and every other way out is closed, so this is the real protocol,
// ratchet and database without a network. A computer's side of the same protocol
// is tested in crates/transfer-core.
import { expect, test, type Page } from "@playwright/test";
import { call, two } from "./engines";

/* eslint-disable @typescript-eslint/no-explicit-any */
const texts = async (page: Page, id: string) =>
  (await call(page, "list", id)).map((m: any) => m.text);

test("messages go both ways, sealed, and each arrives once", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "write", idb, "Hello");
  await call(a, "write", idb, "Second");
  expect(await call(a, "hand", idb)).toBe("done");
  expect(await texts(b, ida)).toEqual(["Hello", "Second"]);
  expect((await call(a, "list", idb)).map((m: any) => m.to[0].state)).toEqual([
    "delivered",
    "delivered",
  ]);

  const [first] = await call(b, "list", ida);
  await call(b, "write", ida, "An answer", first.id);
  expect(await call(b, "hand", ida)).toBe("done");
  const answer = (await call(a, "list", idb)).at(-1);
  expect(answer).toMatchObject({
    mine: false,
    text: "An answer",
    quote: { mine: true, text: "Hello" },
  });
  // Nothing waits any more, so nothing goes twice.
  expect(await call(a, "hand", idb)).toBe("done");
  expect(await texts(b, ida)).toEqual(["Hello", "Second", "An answer"]);
});

test("a file goes from phone to phone, once it was accepted", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  const bytes = Array.from({ length: 5000 }, (_, i) => i % 251);
  await call(a, "send", "out-1", idb, "photo.jpg", bytes);
  const asked = async () =>
    (await call(b, "told")).find((c: any) => c.state === "Request");
  await expect.poll(asked).toMatchObject({
    from: ida,
    message: "For you",
    files: [{ name: "photo.jpg", size: 5000 }],
  });
  expect(await call(b, "files")).toEqual({});
  await call(b, "accept", (await asked()).id);
  for (const page of [a, b])
    await expect
      .poll(async () => (await call(page, "told")).at(-1).state)
      .toBe("Complete");
  expect(Object.values(await call(b, "files"))).toEqual([bytes]);
});

// A browser's channel takes seconds to recover once a burst overran the other
// end: the first large file between two phones stood still for 9 to 19 seconds.
test("a phone never has more than 512 KB on the way at once", async ({
  browser,
}) => {
  const { a, b, idb, wire } = await two(browser);
  const size = 6_000_000;
  await call(a, "sendZeros", "out-1", idb, "film.mov", size);
  const asked = async () =>
    (await call(b, "told")).find((c: any) => c.state === "Request");
  await expect.poll(asked).toBeTruthy();
  wire.delay = 150;
  await call(b, "accept", (await asked()).id);
  await expect
    .poll(async () => (await call(a, "told")).at(-1).state, { timeout: 25_000 })
    .toBe("Complete");
  expect(await call(b, "sizes")).toEqual([size]);
  // Nothing sent within one round trip can have been confirmed yet.
  let most = 0;
  for (const [from] of wire.sent)
    most = Math.max(
      most,
      wire.sent
        .filter(([at]) => at >= from && at < from + 2 * wire.delay)
        .reduce((n, [, bytes]) => n + bytes, 0),
    );
  // It did fill up, less so where packets are carried slowly (a busy CI), and
  // packets are a little larger than what they carry.
  expect(most).toBeGreaterThan(128 * 1024);
  expect(most).toBeLessThan(600 * 1024);
});

// What was sent may still wait in the phone, and a piece of 1 MB takes long on a slow line.
test("both phones show what has really arrived, in small steps", async ({
  browser,
}) => {
  const { a, b, idb, wire } = await two(browser);
  const size = 2_000_000;
  await call(a, "sendZeros", "out-1", idb, "film.mov", size);
  const asked = async () =>
    (await call(b, "told")).find((c: any) => c.state === "Request");
  await expect.poll(asked).toBeTruthy();
  // At most 512 KB for each round trip of 1.6 s.
  wire.delay = 800;
  await call(b, "accept", (await asked()).id);
  const done = async (page: Page, state: string) =>
    (await call(page, "told"))
      .filter((c: any) => c.state === state && c.done !== undefined)
      .map((c: any) => c.done as number);
  const last = async (page: Page) => (await call(page, "told")).at(-1).state;
  while ((await last(a)) !== "Complete") {
    const sent = (await done(a, "Sending")).at(-1) ?? 0;
    const here = (await done(b, "Receiving")).at(-1) ?? 0;
    expect(sent).toBeLessThanOrEqual(here + 100_000);
    await a.waitForTimeout(100);
  }
  expect(await last(b)).toBe("Complete");
  for (const all of [await done(a, "Sending"), await done(b, "Receiving")]) {
    expect(new Set(all).size).toBeGreaterThan(5);
    expect(all.at(-1)).toBe(size);
    expect(all).toEqual([...all].sort((x, y) => x - y));
  }
});

test("a voice note arrives whole, in pieces small enough to carry", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "say", idb, [50_000, 60_000]);
  expect(await call(a, "hand", idb)).toBe("done");
  const [note, ...more] = await call(b, "list", ida);
  expect(more).toEqual([]);
  expect(note.voice).toEqual({ ms: 3000, parts: 3, whole: true });
  expect(await call(b, "sound", ida, false, note.id)).toEqual({
    size: 110_000,
    type: "audio/webm",
  });
});

test("a reaction, an edit and a deletion arrive, and only the author changes words", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  for (const text of ["Helo", "Wrong place", "Never sent"])
    await call(a, "write", idb, text);
  const mine = await call(a, "list", idb);
  // Changed while it still waited: only the last words ever go.
  await call(a, "alter", idb, mine[2].seq, { do: "delete" });
  expect(await call(a, "hand", idb)).toBe("done");
  const theirs = await call(b, "list", ida);
  expect(theirs.map((m: any) => m.text)).toEqual(["Helo", "Wrong place"]);

  await call(b, "alter", ida, theirs[0].seq, {
    do: "react",
    emoji: "👍",
    on: true,
  });
  expect(await call(b, "hand", ida)).toBe("done");
  await call(a, "alter", idb, mine[0].seq, { do: "edit", text: "Hello" });
  await call(a, "alter", idb, mine[1].seq, { do: "delete" });
  expect(await call(a, "hand", idb)).toBe("done");
  const now = await call(b, "list", ida);
  expect(now).toMatchObject([
    { text: "Hello", edited: true, reactions: [{ emoji: "👍", by: [""] }] },
    { text: "", gone: true, reactions: [] },
  ]);
  const here = await call(a, "list", idb);
  expect(here[0]).toMatchObject({
    text: "Hello",
    reactions: [{ emoji: "👍", by: [idb] }],
    follows: [{ state: "delivered" }],
  });
  await expect(
    call(b, "alter", ida, theirs[0].seq, { do: "edit", text: "Mine now" }),
  ).rejects.toThrow("Only its author");
});

test("after both pages were closed the conversation goes on", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser);
  await call(a, "write", idb, "Before");
  expect(await call(a, "hand", idb)).toBe("done");
  for (const [page, seed, other] of [
    [a, 1, idb],
    [b, 2, ida],
  ] as const) {
    await call(page, "stop");
    await page.reload();
    await expect(page).toHaveTitle("ready");
    await call(page, "start", Array(32).fill(seed));
    await call(page, "link", other, true);
  }
  expect(await texts(b, ida)).toEqual(["Before"]);
  await call(b, "write", ida, "After");
  expect(await call(b, "hand", ida)).toBe("done");
  expect(await texts(a, idb)).toEqual(["Before", "After"]);
});

test("someone who was not allowed is refused, and the message waits", async ({
  browser,
}) => {
  const { a, b, ida, idb } = await two(browser, [true, false]);
  await call(a, "write", idb, "Let me in");
  expect(await call(a, "hand", idb)).toBe("refused");
  expect(await texts(b, ida)).toEqual([]);
  expect((await call(a, "list", idb))[0].to[0]).toMatchObject({
    state: "waiting",
    why: "refused",
  });
});

test("a phone never rings another one", async ({ browser }) => {
  const { a, idb } = await two(browser);
  expect(await call(a, "wake", idb)).toBe(false);
});
