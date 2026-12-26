// Browser storage belongs to the whole host. On a shared one, such as
// subasio-api.github.io, everything Bloop keeps must carry its own name.
import { expect, test } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";

test("everything kept in the browser is named bloop, and nothing else is read", async ({
  page,
}) => {
  await page.addInitScript(() => {
    // Another project's data under everyday names.
    localStorage.setItem("devices", '[{"id":"x","name":"Not ours","route":"r"}]');
    localStorage.setItem("identity", "[1,2,3]");
    localStorage.setItem("history", '"not ours"');
    localStorage.setItem("relay", '"https://not-ours.example"');
  });
  await page.goto(ORIGIN);
  await expect(
    page.getByRole("heading", { name: "Connect your computer" }),
  ).toBeVisible();
  const kept = await page.evaluate(() => ({ ...localStorage }));
  expect(kept.devices).toContain("Not ours");
  expect(kept.identity).toBe("[1,2,3]");
  expect(kept.history).toBe('"not ours"');
  expect(kept.relay).toBe('"https://not-ours.example"');
  const ours = Object.keys(kept).filter(
    (k) => !["devices", "identity", "history", "relay"].includes(k),
  );
  expect(ours.sort()).toEqual([
    "bloop.devices",
    "bloop.history",
    "bloop.identity",
  ]);
  expect(JSON.parse(kept["bloop.identity"])).toHaveLength(32);
});

test("received files wait in a folder named bloop", async ({ page }) => {
  await page.goto(`${ORIGIN}mock-app.html`);
  await page.evaluate(async () => {
    const root = await navigator.storage.getDirectory();
    await root.getDirectoryHandle("received", { create: true });
    const w = window as unknown as {
      __mock: { fill(id: string, f: number, n: string, p: number[][]): Promise<string> };
    };
    await w.__mock.fill("in-1", 0, "a.txt", [[1, 2]]);
  });
  const names = await page.evaluate(async () => {
    const all: string[] = [];
    const root = await navigator.storage.getDirectory();
    for await (const name of (
      root as unknown as { keys(): AsyncIterable<string> }
    ).keys())
      all.push(name);
    return all.sort();
  });
  expect(names).toEqual(["bloop-received", "received"]);
});
