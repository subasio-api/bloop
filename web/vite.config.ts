import { defineConfig, loadEnv } from "vite";
import { checkOrigin } from "./origin";

// Relative addresses, so it works at any path, such as /bloop/ on GitHub Pages.
export default defineConfig(({ mode }) => {
  // Stops the build, before anything is written, if the permanent address is
  // malformed, or missing from a release build (BLOOP_RELEASE=1).
  const env = loadEnv(mode, ".", "BLOOP_");
  const origin = checkOrigin(env.BLOOP_WEB_ORIGIN, env.BLOOP_RELEASE === "1");
  return {
    base: "./",
    // The app compares this with where it is running, at startup.
    define: { __BLOOP_ORIGIN__: JSON.stringify(origin ?? "") },
    build: {
      target: "es2022",
      assetsInlineLimit: 0,
      // request.html holds fixed sample data for the browser checks; it has
      // no engine, storage or network access.
      rollupOptions: {
        // Absolute, from this file: relative inputs resolve from the working
        // directory, which is not web/ when run as `vite build web`.
        input: {
          index: decodeURIComponent(new URL("./index.html", import.meta.url).pathname),
          request: decodeURIComponent(new URL("./request.html", import.meta.url).pathname),
          // The real screens on a stand-in engine, for the browser checks.
          "mock-app": decodeURIComponent(new URL("./mock-app.html", import.meta.url).pathname),
        },
      },
    },
    worker: { format: "es" },
  };
});
