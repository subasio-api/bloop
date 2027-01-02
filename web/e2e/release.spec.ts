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
  // The numeric MSI version belongs to a candidate only, and the rest stays as it was.
  const path = "src-tauri/tauri.conf.json";
  const config = JSON.parse(read(path));
  const { wix } = config.bundle.windows;
  const candidate = structuredClone(config);
  candidate.bundle.windows.wix.version = "9.8.6.1";
  const released = bumped(
    (p: string) => (p === path ? JSON.stringify(candidate) : read(p)),
    "9.8.7",
  ) as Record<string, string>;
  const { windows } = JSON.parse(released[path]).bundle;
  expect(windows).toEqual(config.bundle.windows);
  expect(wix.version).toBeUndefined();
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
  expect(notes.join(" ")).toMatch(/Calls: .* off until you turn it on/);
});

test("the update feed names a package for every system the release is for", () => {
  const release = read(".github/workflows/release.yml");
  const feed = read("scripts/publish-feed.mjs");
  for (const [name, kind] of [
    ["windows-x86_64-nsis", ".exe"],
    ["windows-x86_64-msi", ".msi"],
    ["linux-x86_64-appimage", ".AppImage"],
    ["linux-x86_64-deb", ".deb"],
  ]) {
    expect(feed).toContain(`"${name}"`);
    // Signed, and the signature checked, before it is published.
    expect(release.split(`dist-release/*${kind}`).length, kind).toBeGreaterThan(2);
  }
});
