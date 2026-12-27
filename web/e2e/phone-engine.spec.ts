// Two real phone engines, each with its own encrypted store, in two separate
// browsers on this computer. The check carries the packets of their direct
// channel, and every other way out is closed, so this is the real protocol,
// ratchet and database without a network. A computer's side of the same protocol
// is tested in crates/transfer-core.
import { expect, test, type Browser, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
/* eslint-disable @typescript-eslint/no-explicit-any */
const call = (page: Page, name: string, ...args: unknown[]) =>
  page.evaluate(
    ([name, args]) => (window as any).__phone[name as string](...(args as [])),
    [name, args] as const,
  ) as Promise<any>;

async function phone(browser: Browser, out: (text: string) => void) {
  const context = await browser.newContext();
  await context.route(
    (url) => url.origin !== new URL(ORIGIN).origin,
    (route) => route.abort(),
  );
  await context.routeWebSocket(/.*/, (ws) => void ws.close());
  const page = await context.newPage();
  await page.exposeBinding("__packet", (_, text: string) => out(text));
  await page.goto(new URL("engine-check.html", ORIGIN).href);
  await expect(page).toHaveTitle("ready");
  return page;
}
async function two(browser: Browser, friends = [true, true]) {
  const pages: Page[] = [];
  /** `delay`: how long a packet travels, in ms. `sent`: what the first phone sent. */
  const wire = { open: true, delay: 0, sent: [] as [number, number][] };
  const carry = (to: number) => (text: string) => {
    if (to === 1) wire.sent.push([Date.now(), (text.length * 3) / 4]);
    const hand = () => void call(pages[to], "received", text).catch(() => {});
    if (!wire.open) return;
    if (wire.delay) setTimeout(hand, wire.delay);
    else hand();
  };
  pages.push(await phone(browser, carry(1)));
  pages.push(await phone(browser, carry(0)));
  const ids: string[] = await Promise.all(
    pages.map((p, i) => call(p, "start", Array(32).fill(i + 1))),
  );
  await Promise.all(
    pages.map((p, i) => call(p, "link", ids[1 - i], friends[i])),
  );
  return { a: pages[0], b: pages[1], ida: ids[0], idb: ids[1], wire };
}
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
