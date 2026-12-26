// Offline checks for the incoming request panel. request.html mounts the real
// panel component with fixed sample data and no engine, so Accept and Decline
// can be clicked without any socket, relay or pairing.
import { expect, test } from "@playwright/test";

const ORIGIN = process.env.BLOOP_TEST_ORIGIN ?? "http://localhost:4173/";
const PAGE = new URL("request.html", ORIGIN).href;

for (const [name, width, height] of [
  ["phone", 375, 812],
  ["desktop", 1280, 800],
] as const) {
  test.describe(`request panel at ${name} width`, () => {
    test.beforeEach(async ({ page }) => {
      await page.setViewportSize({ width, height });
    });

    test("Accept and Decline answer the right request, with no errors", async ({
      page,
    }) => {
      const errors: string[] = [];
      page.on("pageerror", (e) => errors.push(e.message));
      page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
      await page.goto(PAGE);

      const many = page.locator("section.panel", { hasText: "250 files" });
      const one = page.locator("section.panel", { hasText: "photo.jpg" });
      await expect(many.getByRole("heading")).toHaveText(
        "Alex's Mac wants to send 250 files",
      );
      await expect(many.getByText("Slides for Monday")).toBeVisible();
      await expect(one.getByRole("heading")).toHaveText(
        "Alex's Mac wants to send photo.jpg",
      );
      // A single file has nothing to list.
      await expect(one.getByText("See files")).toHaveCount(0);

      await many.getByRole("button", { name: "Accept" }).click();
      await one.getByRole("button", { name: "Decline" }).click();
      await expect(page.getByTestId("answers").locator("li")).toHaveText([
        "accept:many:all",
        "decline:one",
      ]);

      // No sideways scrolling.
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      expect(errors).toEqual([]);
    });

    test("Accept sends only the ticked files, and needs at least one", async ({
      page,
    }) => {
      await page.goto(PAGE);
      const trio = page.locator("section.panel", { hasText: "3 files" });
      await trio.getByText("See files").click();
      const boxes = trio.getByRole("checkbox");
      await expect(boxes).toHaveCount(3);
      await expect(boxes.first()).toBeChecked();
      // The 250-file and one-file panels offer no choice.
      await expect(
        page.locator("section.panel", { hasText: "250 files" }).getByRole("checkbox"),
      ).toHaveCount(0);

      await trio.getByRole("checkbox", { name: /green\.txt/ }).uncheck();
      await expect(trio.getByText("2 files chosen, 4.0 MB")).toBeVisible();
      await trio.getByRole("button", { name: "Accept" }).click();
      await expect(page.getByTestId("answers").locator("li")).toHaveText([
        "accept:trio:0,2",
      ]);

      await trio.getByRole("checkbox", { name: /red\.txt/ }).uncheck();
      await trio.getByRole("checkbox", { name: /blue\.txt/ }).uncheck();
      await expect(trio.getByRole("button", { name: "Accept" })).toBeDisabled();
      await expect(
        trio.getByText("No files chosen. Tick at least one to accept."),
      ).toBeVisible();
      await expect(trio.getByText(/0 files chosen/)).toHaveCount(0);
      await trio.getByRole("checkbox", { name: /blue\.txt/ }).check();
      await trio.getByRole("checkbox", { name: /red\.txt/ }).check();
      await trio.getByRole("checkbox", { name: /green\.txt/ }).check();
      await trio.getByRole("button", { name: "Accept" }).click();
      await expect(page.getByTestId("answers").locator("li").last()).toHaveText(
        "accept:trio:all",
      );
    });

    test("each listed file shows a type placeholder, hidden from screen readers", async ({
      page,
    }) => {
      await page.goto(PAGE);
      const trio = page.locator("section.panel", { hasText: "3 files" });
      await trio.getByText("See files").click();
      const thumbs = trio.locator("li .thumb");
      await expect(thumbs).toHaveText(["TXT", "TXT", "TXT"]);
      await expect(thumbs.first()).toHaveAttribute("aria-hidden", "true");
      // The checkbox's name stays the file name alone.
      await expect(
        trio.getByRole("checkbox", { name: "green.txt", exact: true }),
      ).toHaveCount(1);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
    });

    test("sender previews are drawn, and refused ones keep the type placeholder", async ({
      page,
    }) => {
      const errors: string[] = [];
      page.on("pageerror", (e) => errors.push(e.message));
      page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
      await page.goto(PAGE);
      const pics = page.locator("section.panel", { hasText: "4 files" });
      await pics.getByText("See files").click();
      const rows = pics.locator("li");
      await expect(rows).toHaveCount(4);

      // The good preview fills its square and is the picture it claims to be.
      const beach = rows.filter({ hasText: "beach.png" });
      await expect(beach.locator(".thumb canvas")).toBeVisible();
      await expect(beach.locator(".thumb")).toHaveText("");
      await expect(beach.locator(".thumb")).toHaveAttribute("aria-hidden", "true");
      const pixel = await beach
        .locator(".thumb canvas")
        .evaluate((c: HTMLCanvasElement) => [
          ...c.getContext("2d")!.getImageData(40, 40, 1, 1).data,
        ]);
      expect(pixel[0]).toBeGreaterThan(150);
      expect(pixel[1]).toBeLessThan(80);
      expect(pixel[3]).toBe(255);

      // Not a picture, a type that could carry script, and too large: none
      // is drawn, and each row still says what kind of file it is.
      for (const [name, text] of [
        ["broken.png", "PNG"],
        ["drawing.svg", "SVG"],
        ["huge.jpg", "JPG"],
      ]) {
        const row = rows.filter({ hasText: name });
        await expect(row.locator(".thumb")).toHaveText(text);
        await expect(row.locator(".thumb canvas")).toBeHidden();
      }
      // Previews never become image addresses the page loads.
      await expect(page.locator("img")).toHaveCount(0);
      // The checkbox-free panel still answers normally.
      await pics.getByRole("button", { name: "Accept" }).click();
      await expect(page.getByTestId("answers").locator("li")).toHaveText([
        "accept:pics:all",
      ]);
      expect(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
      ).toBe(false);
      expect(errors).toEqual([]);
    });

    test("See files lists 200 of a larger bundle and says all are taken", async ({
      page,
    }) => {
      await page.goto(PAGE);
      const many = page.locator("section.panel", { hasText: "250 files" });
      await many.getByText("See files").click();
      await expect(many.locator("li")).toHaveCount(200);
      await expect(
        many.getByText("Showing 200 of 250. Accepting takes all of them."),
      ).toBeVisible();
    });
  });
}
