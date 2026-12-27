import { defineConfig, loadEnv } from "vite";
import { checkOrigin } from "./origin";

const page = (name: string) =>
  decodeURIComponent(new URL(`./${name}.html`, import.meta.url).pathname);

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
      rollupOptions: {
        // Absolute, from this file: relative inputs resolve from the working
        // directory, which is not web/ when run as `vite build web`.
        input: {
          index: page("index"),
          // Only the browser checks get these (`--mode test`): request.html
          // holds fixed sample data, and mock-app.html is the real screens on
          // a stand-in engine, and engine-check.html is the real engine without
          // screens, and reach-check.html has the Reach page over it, and call-check.html
          // makes a real call. None of them belongs on the published site.
          ...(mode === "test" && {
            request: page("request"),
            "mock-app": page("mock-app"),
            "engine-check": page("engine-check"),
            "reach-check": page("reach-check"),
            "call-check": page("call-check"),
          }),
        },
      },
    },
    worker: { format: "es" },
  };
});
