import { defineConfig } from "@playwright/test";

// Checks web/dist, the built phone app, as GitHub Pages will serve it. Build it
// first: `sh scripts/build-web.sh`, then `npm run test:pages`.
export default defineConfig({
  testDir: "web/pages-check",
  outputDir: "target/pages-check",
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? "github" : "line",
});
