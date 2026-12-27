// With every optional module off, Bloop must cost what 0.6.0 costs. This
// builds v0.6.0 and this version on this computer, starts each, and compares.
//
//   npm run test:footprint            the engine; must match exactly
//   npm run test:footprint -- --app   the Mac app too, started for a moment
//                                     with its own identity and data folder
//
// Mac and Linux only. What the window shows is compared by
// web/e2e/zero-footprint.spec.ts, on every computer.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import { availableParallelism, homedir } from "node:os";
import { join, resolve } from "node:path";

const BASE = "v0.6.0";
const app = process.argv.includes("--app");
assert(process.platform !== "win32", "Not measured on Windows.");
assert(!app || process.platform === "darwin", "--app is for a Mac.");

const here = resolve(import.meta.dirname, "..");
const work = join(here, "target/footprint");
const old = join(work, BASE);
const probe = "crates/transfer-core/examples/footprint.rs";
const get = (cmd, args, options) =>
  execFileSync(cmd, args, {
    cwd: here,
    encoding: "utf8",
    maxBuffer: 1 << 28,
    ...options,
  });
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// The released source, unpacked beside the build output, never checked out.
if (!existsSync(join(old, "Cargo.toml"))) {
  mkdirSync(old, { recursive: true });
  const tar = get("git", ["archive", "--format=tar", BASE], { encoding: null });
  execFileSync("tar", ["-xf", "-", "-C", old], { input: tar });
}
mkdirSync(join(old, "crates/transfer-core/examples"), { recursive: true });
cpSync(join(here, probe), join(old, probe));

const trees = [
  { name: BASE, dir: old, target: join(work, "build-old") },
  { name: "this version", dir: here, target: join(work, "build-new") },
];
/** Both at once, each on half the processors. */
const both = (run) => Promise.all(trees.map(run));
const build = (tree, cmd, args, env = {}) =>
  new Promise((done, fail) => {
    let said = "";
    const p = spawn(cmd, args, {
      cwd: tree.dir,
      env: {
        ...process.env,
        CARGO_TARGET_DIR: tree.target,
        CARGO_BUILD_JOBS: String(Math.max(1, availableParallelism() >> 1)),
        ...env,
      },
    });
    for (const s of [p.stdout, p.stderr]) s.on("data", (d) => (said += d));
    p.on("error", fail);
    p.on("close", (code) =>
      code ? fail(new Error(`${tree.name}: ${said.slice(-4000)}`)) : done(),
    );
  });

function compare(what, before, after) {
  const count = (v) => (Array.isArray(v) ? v.length : v);
  for (const key of Object.keys(before))
    console.log(`${what} ${key}: ${count(before[key])} → ${count(after[key])}`);
}

await both((t) =>
  build(t, "cargo", [
    ..."build --locked -p transfer-core --example footprint".split(" "),
  ]),
);
// In turns, and the lower of two readings, for the same reason as inside.
const idle = () =>
  trees.map((t) =>
    JSON.parse(get(join(t.target, "debug/examples/footprint"), [])),
  );
const [engine, again] = [idle(), idle()];
for (const [i, e] of engine.entries())
  for (const key of ["tasks", "open", "threads"])
    e[key] = Math.min(e[key], again[i][key]);
compare("Engine", ...engine);
assert.deepEqual(engine[1], engine[0], "The idle engine changed since 0.6.0");

if (app) {
  if (!existsSync(join(old, "node_modules")))
    symlinkSync(join(here, "node_modules"), join(old, "node_modules"));
  const config = JSON.stringify({ identifier: "app.bloop.transfer.footprint" });
  await both((t, i) =>
    build(
      t,
      "npx",
      [
        ..."tauri build --debug --no-bundle".split(" "),
        ...["--config", "src-tauri/test.conf.json", "--config", config],
      ],
      { BLOOP_DATA_NAME: `Bloop Footprint ${i}` },
    ),
  );
  const seen = [];
  // One after the other, so neither finds the other on the network.
  for (const [i, t] of trees.entries()) {
    const data = join(
      homedir(),
      `Library/Application Support/Bloop Footprint ${i}`,
    );
    rmSync(data, { recursive: true, force: true });
    const p = spawn(join(t.target, "debug/bloop-desktop"), {
      stdio: "ignore",
    });
    try {
      await wait(8000);
      // The system's own helper threads come and go; the fewest seen are
      // the ones that stay.
      let threads = Infinity;
      for (let n = 0; n < 8; n++) {
        await wait(500);
        const list = get("ps", ["-M", "-p", String(p.pid)]).trim();
        threads = Math.min(threads, list.split("\n").length - 1);
      }
      // Program code in memory, by file; the system's shared ones included.
      const libraries = [
        ...new Set(
          get("vmmap", ["-w", String(p.pid)], { stdio: "pipe" })
            .split("\n")
            .filter((l) => l.startsWith("__TEXT "))
            .map((l) => /SM=\S+\s+(\/.*)$/.exec(l)?.[1])
            .filter((l) => l && !l.startsWith(t.target)),
        ),
      ].sort();
      const open = get("lsof", ["-p", String(p.pid), "-Fftn"])
        .split(/^f/m)
        .slice(1)
        .map((o) => ({
          fd: o.split("\n")[0],
          type: /^t(.*)$/m.exec(o)?.[1],
          name: /^n(.*)$/m.exec(o)?.[1] ?? "",
        }));
      seen.push({
        threads,
        open: open.filter((o) => /^\d+$/.test(o.fd)).length,
        libraries,
        files: readdirSync(data).sort(),
      });
    } finally {
      p.kill();
      await wait(1000);
      rmSync(data, { recursive: true, force: true });
    }
  }
  compare("App", ...seen);
  assert.deepEqual(seen[1].files, seen[0].files, "The app keeps other files");
  assert(seen[0].libraries.length > 100, "The libraries could not be read");
  const more = seen[1].libraries.filter((l) => !seen[0].libraries.includes(l));
  assert.deepEqual(more, [], "The app loads other libraries");
  // WebKit and the system add or drop a few by themselves.
  for (const key of ["threads", "open"])
    assert(seen[1][key] <= seen[0][key] + 3, `The app has more ${key}`);
}
console.log("Same as " + BASE);
