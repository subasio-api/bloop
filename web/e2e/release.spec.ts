// The release scripts, checked without releasing anything.
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { VERSION_FILES, bumped } from "../../scripts/version.mjs";
import { namesHome } from "../../scripts/private-paths.mjs";

const read = (path: string) => readFileSync(path, "utf8");

test("a release changes the version everywhere it is written", () => {
  const files = bumped(read, "9.8.7") as Record<string, string>;
  const now = JSON.parse(read("src-tauri/tauri.conf.json")).version;
  // The core's tests refuse a release where these three differ.
  expect(files["crates/protocol/src/more.rs"]).toContain(
    'pub const RELEASE: &str = "9.8.7";',
  );
  expect(files["src-tauri/Cargo.toml"]).toMatch(/^version = "9\.8\.7"$/m);
  expect(JSON.parse(files["src-tauri/tauri.conf.json"]).version).toBe("9.8.7");
  expect(JSON.parse(files["src-tauri/test.conf.json"]).version).toBe("9.8.7");
  expect(files["Cargo.lock"]).toContain(
    'name = "bloop-desktop"\nversion = "9.8.7"',
  );
  for (const path of VERSION_FILES) {
    const [was, is] = [read(path), files[path]];
    expect(is, path).not.toBe(was);
    // Nothing else moves in the files that hold more than settings.
    if (!path.endsWith(".json"))
      expect(is.replace("9.8.7", now), path).toBe(was);
  }
  // The numeric MSI version belongs to a candidate only.
  expect(files["src-tauri/tauri.conf.json"]).not.toContain('"wix"');
});

test("the release script uses that list, and ship checks for private paths", () => {
  expect(read("scripts/release.mjs")).toContain("bumped(");
  expect(read("scripts/ship.mjs")).toContain("namesHome(");
  expect(read("scripts/ship.mjs")).toContain("cleanBuildEnv(");
});

test("a build that names a home folder is noticed", () => {
  const file = join(mkdtempSync(join(tmpdir(), "bloop-")), "app");
  writeFileSync(file, "\0\x01/home/someone/.cargo/registry\0");
  expect(namesHome(file, "/home/someone")).toBe(true);
  expect(namesHome(file, "/home/else")).toBe(false);
});

test("the app's release notes describe this release", () => {
  const notes = JSON.parse(read("ui/changes.json")) as string[];
  expect(notes.join(" ")).toMatch(/Messages: .* off until you turn it on/);
  expect(notes).toContain(
    "Canceling on the receiving device now always shows Canceled on the sender.",
  );
  expect(notes.join(" ")).toMatch(/Reach: .* off until you turn it on/);
  expect(notes.join(" ")).toMatch(
    /Calls: .* off until you turn it on/,
  );
});
