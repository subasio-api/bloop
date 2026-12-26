// Offline count of the touches between opening Bloop and a send starting, on
// the app's own screens over a stand-in engine (mock-app.html). The plan asks
// for 3 or fewer. Every tap on one of the app's buttons counts one. The
// phone's own photo picker counts one for its confirming button, and a paste
// counts two (touch and hold, then the system's Paste), which is the most iOS
// asks for. Choosing the photos inside the picker is the phone's own work and
// cannot be seen here, so one photo is assumed. This does not measure a real
// iPhone. No socket opens.
import { expect, test, type Page } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("mock-app.html", ORIGIN).href;
const MAC = { id: "ab".repeat(32), name: "MacBook", route: "r-mac" };
const PC = { id: "cd".repeat(32), name: "Desk PC", route: "r-pc" };
const LIMIT = 3;

type Mock = {
  sends: { route: string; names: string[]; message: string }[];
};

async function launch(page: Page, devices: object[]) {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.addInitScript((list) => {
    if (localStorage.getItem("bloop.devices") === null)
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
  }, devices);
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  await page.goto(PAGE);
  await expect(page.getByRole("heading", { name: "Bloop" })).toBeVisible();
  return errors;
}

const sends = (page: Page) =>
  page.evaluate(() => (window as unknown as { __mock: Mock }).__mock.sends);

/** The clipboard handing the page a photo, as a paste on the page itself. */
const pastePhoto = (page: Page) =>
  page.evaluate(() => {
    const data = new DataTransfer();
    data.items.add(new File(["photo"], "shot.png", { type: "image/png" }));
    document.body.dispatchEvent(
      new ClipboardEvent("paste", {
        clipboardData: data,
        bubbles: true,
        cancelable: true,
      }),
    );
  });

test("one computer: choose, pick, send is three touches", async ({ page }) => {
  const errors = await launch(page, [MAC]);
  let taps = 0;
  await page.getByRole("button", { name: "Choose photos or files" }).click();
  taps++;
  // The phone's picker, confirmed once.
  await page.locator('input[type="file"]').setInputFiles([
    { name: "a.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  taps++;
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  taps++;
  await expect.poll(async () => (await sends(page)).length).toBe(1);
  expect((await sends(page))[0]).toMatchObject({
    route: MAC.route,
    names: ["a.jpg"],
  });
  expect(taps).toBeLessThanOrEqual(LIMIT);
  expect(errors).toEqual([]);
});

test("a computer tapped first sends as soon as the picker closes: two touches", async ({
  page,
}) => {
  const errors = await launch(page, [MAC, PC]);
  let taps = 0;
  await page.getByTitle("Choose files for Desk PC").click();
  taps++;
  await page.locator('input[type="file"]').setInputFiles([
    { name: "b.jpg", mimeType: "image/jpeg", buffer: Buffer.from("photo") },
  ]);
  taps++;
  await expect.poll(async () => (await sends(page)).length).toBe(1);
  expect((await sends(page))[0]).toMatchObject({
    route: PC.route,
    names: ["b.jpg"],
  });
  expect(taps).toBeLessThanOrEqual(LIMIT);
  expect(errors).toEqual([]);
});

test("a pasted photo to the only computer: paste then send is three touches", async ({
  page,
}) => {
  const errors = await launch(page, [MAC]);
  // Touch and hold, then Paste.
  let taps = 2;
  await pastePhoto(page);
  await expect(page.getByText("shot.png")).toBeVisible();
  await page.getByRole("button", { name: "Send to MacBook" }).last().click();
  taps++;
  await expect.poll(async () => (await sends(page)).length).toBe(1);
  expect((await sends(page))[0]).toMatchObject({
    route: MAC.route,
    names: ["shot.png"],
  });
  expect(taps).toBeLessThanOrEqual(LIMIT);
  expect(errors).toEqual([]);
});

test("a pasted photo with two computers: paste then tap the computer", async ({
  page,
}) => {
  const errors = await launch(page, [MAC, PC]);
  let taps = 2;
  await pastePhoto(page);
  await expect(page.getByText("shot.png")).toBeVisible();
  await page.getByTitle("Send to MacBook").click();
  taps++;
  await expect.poll(async () => (await sends(page)).length).toBe(1);
  expect((await sends(page))[0]).toMatchObject({
    route: MAC.route,
    names: ["shot.png"],
  });
  expect(taps).toBeLessThanOrEqual(LIMIT);
  expect(errors).toEqual([]);
});
