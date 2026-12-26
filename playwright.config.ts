import { defineConfig } from "@playwright/test";

// The browser checks in web/e2e. They open the built phone app and the built
// desktop window on this computer only; no relay, socket or real device is
// used. Build first: `npm run test:e2e` does both, and puts the phone app with
// its test pages in target/web-test, apart from the one that is published.
export default defineConfig({
  testDir: "web/e2e",
  outputDir: "target/e2e",
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? "github" : "line",
  use: { browserName: "chromium", trace: "retain-on-failure" },
  webServer: [
    {
      command: "npx vite preview web --outDir ../target/web-test --port 4173 --strictPort",
      url: "http://localhost:4173/",
      reuseExistingServer: false,
    },
    {
      command: "npx vite preview ui --port 4174 --strictPort",
      url: "http://localhost:4174/",
      reuseExistingServer: false,
    },
  ],
});
