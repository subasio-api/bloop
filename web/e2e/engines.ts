// Two real phone engines in two separate browsers on this computer. The check
// carries the packets of their direct channel, and every other way out is closed.
import { expect, type Browser, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
/* eslint-disable @typescript-eslint/no-explicit-any */
export const call = (page: Page, name: string, ...args: unknown[]) =>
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
export async function two(browser: Browser, friends = [true, true]) {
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
