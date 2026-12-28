import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import assert from "node:assert/strict";
import { cleanBuildEnv, namesHome } from "./private-paths.mjs";

const get = (bin, ...args) =>
  execFileSync(bin, args, { encoding: "utf8" }).trim();
const run = (bin, ...args) => execFileSync(bin, args, { stdio: "inherit" });
const git = (...args) => get("git", ...args);
const read = (f) => JSON.parse(readFileSync(f, "utf8"));
const version = process.argv[2],
  tag = "v" + version;
const branch = "codex/desktop-preview";
assert.match(version ?? "", /^\d+\.\d+\.\d+$/);
assert.equal(process.platform, "darwin");
assert.equal(process.arch, "arm64");
assert.equal(git("branch", "--show-current"), branch);
assert.equal(
  git("status", "--porcelain"),
  "",
  "Commit changes before shipping.",
);
assert.equal(
  get(
    "gh",
    "repo",
    "view",
    "--json",
    "nameWithOwner",
    "--jq",
    ".nameWithOwner",
  ),
  "subasio-api/bloop",
);
assert.match(
  git("remote", "get-url", "--push", "origin"),
  /github\.com[:/]subasio-api\/bloop(\.git)?$/,
);
run("git", "fetch", "origin", "--tags");
run("git", "merge-base", "--is-ancestor", "origin/" + branch, "HEAD");
const changes = read("ui/changes.json");
assert(
  changes.length && changes.every((c) => typeof c === "string" && c.trim()),
);
if (read("src-tauri/tauri.conf.json").version !== version) {
  run("node", "scripts/release.mjs", version);
}
assert.equal(
  git("rev-list", "-n", "1", tag),
  git("rev-parse", "HEAD"),
  "Use a fresh version for a new commit",
);
const path = "target/release/bundle/";
const dmg = path + `dmg/Bloop_${version}_aarch64.dmg`;
const archive = path + "macos/Bloop.app.tar.gz";
run("npm", "ci");
run("npm", "run", "build");
run("cargo", "fmt", "--all", "--check");
run(
  "cargo",
  "clippy",
  "--workspace",
  "--all-targets",
  "--locked",
  "--",
  "-D",
  "warnings",
);
run("cargo", "test", "--workspace", "--locked");
// The same certificate every time, or macOS takes the update for another app.
const signer = get("sh", "scripts/mac-signing.sh", "identity");
// Cargo does not notice new flags for C, and would keep what it built before.
run("cargo", "clean", "--release", "-p", "opusic-sys");
execFileSync("npm", ["run", "tauri", "build", "--", "--bundles", "app,dmg"], {
  stdio: "inherit",
  env: { ...cleanBuildEnv(), APPLE_SIGNING_IDENTITY: signer },
});
assert(
  !namesHome(path + "macos/Bloop.app/Contents/MacOS/bloop-desktop"),
  "The app names this computer's home folder. Do not publish it.",
);
run("codesign", "--verify", "--deep", "--strict", path + "macos/Bloop.app");
assert(
  get("codesign", "-d", "-r-", path + "macos/Bloop.app").includes(
    `certificate leaf = H"${signer.toLowerCase()}"`,
  ),
  "The app is not signed with Bloop's certificate.",
);
run("hdiutil", "verify", dmg);
assert.equal(
  get(
    "plutil",
    "-extract",
    "CFBundleShortVersionString",
    "raw",
    path + "macos/Bloop.app/Contents/Info.plist",
  ),
  version,
);
run(
  "tar",
  "--no-mac-metadata",
  "-czf",
  archive,
  "-C",
  path + "macos",
  "Bloop.app",
);
assert.equal(git("status", "--porcelain"), "");
const digest = (file) =>
  createHash("sha256").update(readFileSync(file)).digest("hex");
const notes = path + "release-notes.md";
writeFileSync(
  notes,
  `## Install Bloop

- **Apple silicon Mac** — Download Bloop_${version}_aarch64.dmg and drag Bloop into Applications.
- **Windows x64** — Download Bloop_${version}_x64-setup.exe. An MSI is also available for managed installs.

Quit any older copy from the tray before replacing it. Versions through 0.3.0 need a manual install. Starting with 0.4.0, Bloop checks for signed updates in normal mode and installs a ready update. The installers have no Apple notarization or Windows publisher certificate. Check SHA256SUMS.txt before opening. The .sig files and latest.json are for the updater.

## Changes

${changes.map((c) => "- " + c).join("\n")}

The phone app is at https://subasio-api.github.io/bloop/ and needs no account. Its transfers are end-to-end encrypted.

Use phone sharing without internet only on trusted Wi-Fi. It uses unencrypted HTTP and remains active when the window closes. Use Stop sharing to revoke the link.
`,
);
run("git", "push", "--atomic", "origin", branch, tag);
const releases = JSON.parse(
  get("gh", "release", "list", "--limit", "100", "--json", "tagName,isDraft"),
);
const existing = releases.find((r) => r.tagName === tag);
if (existing) {
  assert(existing.isDraft, "Already published");
  run("gh", "release", "upload", tag, dmg, archive, "--clobber");
} else {
  run(
    "gh",
    "release",
    "create",
    tag,
    "--draft",
    "--verify-tag",
    "--title",
    "Bloop " + tag,
    "--notes-file",
    notes,
    dmg,
    archive,
  );
}
run(
  "gh",
  "workflow",
  "run",
  "release.yml",
  "--ref",
  tag,
  "-f",
  "mac_sha256=" + digest(archive),
  "-f",
  "dmg_sha256=" + digest(dmg),
);
console.log(
  "Watch the release at https://github.com/subasio-api/bloop/actions/workflows/release.yml",
);
