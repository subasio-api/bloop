// Files chosen in the phone's picker are checked before they join the list,
// which can take a while for photos still in iCloud. What the person does to
// the list meanwhile must stand.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

type Mock = { sends: { names: string[] }[] };
const sends = (page: Page) =>
  page.evaluate(() =>
    (window as unknown as { __mock: Mock }).__mock.sends.map((s) => s.names),
  );
const pick = (page: Page, name: string) =>
  page.locator('input[type="file"]').setInputFiles([
    { name, mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);

test("files sent while more are being checked are not sent again", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.addInitScript((list) => {
    localStorage.setItem("bloop.devices", JSON.stringify(list));
    class NoPeer extends EventTarget {
      connectionState = "new";
      iceGatheringState = "new";
      createDataChannel() {
        return {};
      }
      createOffer() {
        return Promise.reject(new Error("no network in this check"));
      }
      close() {}
    }
    Object.defineProperty(window, "RTCPeerConnection", { value: NoPeer });
    // A photo named slow.* takes a while to come down from iCloud.
    const slice = File.prototype.slice;
    File.prototype.slice = function (...a) {
      const part = slice.apply(this, a);
      if (this.name.startsWith("slow")) {
        const read = part.arrayBuffer.bind(part);
        part.arrayBuffer = () =>
          new Promise((r) => setTimeout(() => r(read()), 1500));
      }
      return part;
    };
  }, [MAC]);
  await page.goto(PAGE);
  await pick(page, "first.jpg");
  await expect(page.getByText("first.jpg").first()).toBeVisible();
  await pick(page, "slow.jpg");
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  await expect.poll(() => sends(page)).toEqual([["first.jpg"]]);
  // The slow photo joins an empty list; the first is not back in it.
  await page.waitForTimeout(1800);
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  await expect.poll(() => sends(page)).toEqual([["first.jpg"], ["slow.jpg"]]);
});
