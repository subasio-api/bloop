// Offline check: when the browser refuses to save (private mode, full quota),
// the app still opens, shows the computer it already has, says nothing will be
// remembered, and raises no page or console errors. WebSocket never connects.
import { expect, test } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };

test.use({ viewport: { width: 375, height: 700 } });

test("a browser that refuses to save still opens and says so", async ({
  page,
}) => {
  await page.addInitScript((mac) => {
    localStorage.setItem("bloop.devices", JSON.stringify([mac]));
    Storage.prototype.setItem = () => {
      throw new DOMException("full", "QuotaExceededError");
    };
    class Silent extends EventTarget {
      static CONNECTING = 0;
      static OPEN = 1;
      static CLOSING = 2;
      static CLOSED = 3;
      readyState = 0;
      binaryType = "blob";
      bufferedAmount = 0;
      send() {}
      close() {
        this.readyState = 3;
      }
    }
    Object.defineProperty(window, "WebSocket", { value: Silent });
  }, MAC);
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(e.message));
  page.on("console", (m) => {
    if (m.type() === "error") problems.push(m.text());
  });
  await page.goto(ORIGIN);

  await expect(page.getByLabel("Devices", { exact: true })).toContainText("MacBook");
  await expect(page.getByLabel("Devices", { exact: true })).toContainText(
    "won't save your devices",
  );
  const overflow = await page.evaluate(
    () => document.documentElement.scrollWidth > innerWidth,
  );
  expect(overflow).toBe(false);
  expect(problems).toEqual([]);
});
