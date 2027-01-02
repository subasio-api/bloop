import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import assert from "node:assert/strict";

const json = (name) => JSON.parse(readFileSync(name, "utf8"));
const { version } = json("src-tauri/tauri.conf.json");
const notes = json("ui/changes.json")
  .map((line) => "- " + line)
  .join("\n");
const repo = "subasio-api/bloop";
const tag = "v" + version;
assert.equal(process.env.GITHUB_REPOSITORY, repo);
assert.equal(process.env.GITHUB_REF_NAME, tag);
const gh = (...args) => execFileSync("gh", args, { encoding: "utf8" }).trim();
const draft = () =>
  JSON.parse(gh("release", "view", tag, "--json", "isDraft,assets"));
assert(draft().isDraft);
const dir = "dist-release/";
const asset = (name) => ({
  signature: readFileSync(dir + name + ".sig", "utf8").trim(),
  url: `https://github.com/${repo}/releases/download/${tag}/${name}`,
});
const nsis = asset(`Bloop_${version}_x64-setup.exe`);
// Only the Mac that holds Bloop's certificate can build for Macs. Without its archive this
// release is for Windows and phones, and a Mac keeps what it has.
const mac = "Bloop.app.tar.gz";
const appImage = asset(`Bloop_${version}_amd64.AppImage`);
const platforms = {
  ...(existsSync(dir + mac) && { "darwin-aarch64": asset(mac) }),
  "windows-x86_64": nsis,
  "windows-x86_64-nsis": nsis,
  "windows-x86_64-msi": asset(`Bloop_${version}_x64_en-US.msi`),
  "linux-x86_64": appImage,
  "linux-x86_64-appimage": appImage,
  "linux-x86_64-deb": asset(`Bloop_${version}_amd64.deb`),
};
writeFileSync(
  dir + "latest.json",
  JSON.stringify(
    { version, notes, pub_date: new Date().toISOString(), platforms },
    null,
    2,
  ) + "\n",
);
const digest = (file) =>
  createHash("sha256")
    .update(readFileSync(dir + file))
    .digest("hex");
const files = readdirSync(dir)
  .filter((f) => f !== "SHA256SUMS.txt")
  .sort();
writeFileSync(
  dir + "SHA256SUMS.txt",
  files.map((f) => digest(f) + "  " + f + "\n").join(""),
);
files.push("SHA256SUMS.txt");
gh(
  "release",
  "upload",
  tag,
  "--clobber",
  ...files
    .filter((f) => !f.endsWith(".dmg") && !f.endsWith(".tar.gz"))
    .map((f) => dir + f),
);
const uploaded = draft();
assert(uploaded.isDraft);
assert.deepEqual(uploaded.assets.map((a) => a.name).sort(), files.sort());
for (const file of files) {
  const entry = uploaded.assets.find((a) => a.name === file);
  assert.equal(
    entry.digest,
    "sha256:" + digest(file),
    file + " upload mismatch",
  );
}
gh("release", "edit", tag, "--draft=false", "--latest");
