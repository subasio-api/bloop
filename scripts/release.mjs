import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const version = process.argv[2];
if (!version || !/^\d+\.\d+\.\d+$/.test(version)) {
  throw new Error("Usage: npm run release -- 0.3.1 (use a new x.y.z version)");
}

const run = (args) =>
  execFileSync("git", args, { encoding: "utf8" }).trim();
if (run(["status", "--porcelain"])) {
  throw new Error("Commit your app changes first; the release script needs a clean working tree.");
}

const configPath = "src-tauri/tauri.conf.json";
const cargoPath = "src-tauri/Cargo.toml";
const lockPath = "Cargo.lock";
const config = JSON.parse(readFileSync(configPath, "utf8"));
const current = config.version;
const tuple = (v) => v.split("-")[0].split(".").map(Number);
const greater = (a, b) => {
  const left = tuple(a);
  const right = tuple(b);
  for (let i = 0; i < 3; i++) {
    if (left[i] !== right[i]) return left[i] > right[i];
  }
  return false;
};

// A release candidate is followed by the release of the same number.
if (!greater(version, current) && !current.startsWith(`${version}-`)) {
  throw new Error(`Version ${version} must be greater than the current app version ${current}.`);
}
if (run(["tag", "--list", `v${version}`])) {
  throw new Error(`Tag v${version} already exists; choose a new version.`);
}

config.version = version;
// Only a candidate needs a separate numeric MSI version.
delete config.bundle.windows;
writeFileSync(configPath, `${JSON.stringify(config, null, 2)}\n`);

const cargo = readFileSync(cargoPath, "utf8").replace(
  /^version = "[^"]+"$/m,
  `version = "${version}"`,
);
writeFileSync(cargoPath, cargo);

const lock = readFileSync(lockPath, "utf8").replace(
  /(\[\[package\]\]\nname = "bloop-desktop"\nversion = ")[^"]+("\n)/,
  `$1${version}$2`,
);
writeFileSync(lockPath, lock);

execFileSync("git", ["add", configPath, cargoPath, lockPath], { stdio: "inherit" });
execFileSync("git", ["commit", "-m", `Release Bloop v${version}`], { stdio: "inherit" });
execFileSync("git", ["tag", "-a", `v${version}`, "-m", `Bloop v${version}`], { stdio: "inherit" });

if (!process.env.npm_lifecycle_event || process.env.npm_lifecycle_event !== "ship") console.log(`\nNext run:\ngit push origin codex/desktop-preview\ngit push origin v${version}`);
