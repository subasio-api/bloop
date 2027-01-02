// A phone that locks itself stops web apps, mostly after 30 seconds. So the
// screen stays on while something would end with it: a call, a voice note, a
// window that is watched, a code that is shown. Transfers are in
// paired.spec.ts. On a stand-in engine; none of this proves a real phone.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const ID = "ab".repeat(32);
/* eslint-disable @typescript-eslint/no-explicit-any */

async function launch(page: Page, kept: Record<string, string> = {}) {
  await page.addInitScript(
    ([id, kept]) => {
      const w = window as any;
      localStorage.setItem(
        "bloop.devices",
        JSON.stringify([{ id, name: "Studio", route: "r1" }]),
      );
      for (const [k, v] of Object.entries(kept)) localStorage.setItem(k, v);
      w.__locks = 0;
      Object.defineProperty(navigator, "wakeLock", {
        value: {
          request: async () => {
            w.__locks++;
            return Object.assign(new EventTarget(), {
              release: async () => void w.__locks--,
            });
          },
        },
      });
      navigator.mediaDevices.getUserMedia = async () => {
        const c = new AudioContext();
        const o = c.createOscillator();
        const to = c.createMediaStreamDestination();
        o.connect(to);
        o.start();
        return to.stream;
      };
      RTCPeerConnection.prototype.setRemoteDescription = async () => {};
    },
    [ID, kept] as const,
  );
  await page.goto(`${ORIGIN}mock-app.html`);
  await expect(page.getByText("Studio").first()).toBeVisible();
}
const locks = (page: Page) => page.evaluate(() => (window as any).__locks);

test("the screen stays on during a call, and no longer", async ({ page }) => {
  await launch(page, { "bloop.interact": '{"on":true}' });
  await page.evaluate(() => ((window as any).__mock.call.channel = true));
  await page.locator('[data-tab="calls"]').click();
  expect(await locks(page)).toBe(0);
  await page.getByRole("button", { name: "Call Studio" }).click();
  await expect.poll(() => locks(page)).toBe(1);
  await expect
    .poll(() => page.evaluate(() => (window as any).__mock.asked))
    .toContain("call:r1");
  await page.evaluate(() =>
    (window as any).__mock.call.hear({ say: "declined" }),
  );
  // It is over, and its page is still open.
  await expect(page.getByRole("button", { name: "Call again" })).toBeVisible();
  await expect.poll(() => locks(page)).toBe(0);
});

test("the screen stays on while a voice note is spoken", async ({ page }) => {
  await launch(page, {
    "bloop.message": JSON.stringify({ on: true, with: [ID] }),
  });
  await page.locator('[data-tab="messages"]').click();
  await page.getByRole("button", { name: /^Messages with Studio/ }).click();
  await page.getByRole("button", { name: "Record a voice note" }).click();
  await expect(page.getByText("once you stop")).toBeVisible();
  await expect.poll(() => locks(page)).toBe(1);
  await page.getByRole("button", { name: "Delete" }).click();
  await expect.poll(() => locks(page)).toBe(0);
});

test("the screen stays on while a code is shown", async ({ page }) => {
  await launch(page);
  await page.getByRole("button", { name: "Connect a device" }).click();
  await page.getByRole("button", { name: "Show a code" }).click();
  await expect(page.getByLabel("Your code")).toBeVisible();
  await expect.poll(() => locks(page)).toBe(1);
  await page.getByRole("button", { name: "Type a code" }).click();
  await expect.poll(() => locks(page)).toBe(0);
});
