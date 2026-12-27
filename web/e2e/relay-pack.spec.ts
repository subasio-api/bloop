// The folder for a relay at home, without one: it does not start open to
// everybody, takes the list as Settings writes it, and keeps no record of who
// uses it.
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

test.skip(process.platform === "win32", "It is for a Linux server.");
const PACK = "deploy/self-hosted-relay";
const read = (name: string) => readFileSync(join(PACK, name), "utf8");
const KEY = "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c";

function start(settings?: string) {
  const dir = mkdtempSync(join(tmpdir(), "bloop-relay-"));
  try {
    // Stands for the relay, and says how it was started.
    writeFileSync(join(dir, "iroh-relay"), '#!/bin/sh\necho "started $*"\n');
    chmodSync(join(dir, "iroh-relay"), 0o755);
    const config = join(dir, "iroh-relay.toml");
    if (settings !== undefined) writeFileSync(config, settings);
    const env = { ...process.env, PATH: `${dir}:${process.env.PATH}` };
    const r = spawnSync("sh", [join(PACK, "start.sh"), config], { env });
    return { code: r.status, out: `${r.stdout}`, why: `${r.stderr}` };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
const mine = (list: string) =>
  read("iroh-relay.toml")
    .replace(/relay\.example\.org/, "relay.home.test")
    .replace(/admin@example\.org/, "me@home.test")
    .replace(/\[access\]\nallowlist = \[[^\]]*\]/, list);

test("it starts only with a name of its own and a list of devices", () => {
  const list = `[access]\nallowlist = [\n  "${KEY}", # Studio\n]`;
  expect(start(mine(list))).toMatchObject({ code: 0, why: "" });
  expect(start(mine(list)).out).toMatch(/^started --config-path /);

  // iroh-relay itself would start open to everybody without the file.
  expect(start()).toMatchObject({ code: 1, out: "" });
  expect(start("").why).toContain("devices that may use it");
  expect(start(read("iroh-relay.toml")).why).toContain("hostname and contact");
  for (const nobody of [
    "",
    "[access]\nallowlist = [\n]",
    `[access]\nallowlist = [\n  # "${KEY}",\n]`,
    `# [access]\n# allowlist = ["${KEY}"]`,
    '[access]\nallowlist = ["me"]',
  ])
    expect(start(mine(nobody)), nobody).toMatchObject({ code: 1, out: "" });
});

test("it is private and small: no metrics, no record of devices, few rights", () => {
  const settings = read("iroh-relay.toml");
  expect(settings).toMatch(/^enable_metrics = false$/m);
  expect(settings).toMatch(/^cert_mode = "LetsEncrypt"$/m);
  expect(settings).not.toMatch(/dangerous|everyone/i);
  const compose = read("compose.yaml");
  for (const line of [
    "RUST_LOG: error",
    "read_only: true",
    "cap_drop: [ALL]",
    "cap_add: [NET_BIND_SERVICE]",
    "create_host_path: false",
    "no-new-privileges:true",
    "health.sh",
    "max-size: 1m",
  ])
    expect(compose).toContain(line);
  // The same release line as Bloop itself.
  const version = /name = "iroh-relay"\nversion = "([^"]+)"/.exec(
    readFileSync("Cargo.lock", "utf8"),
  )![1];
  expect(read("Dockerfile")).toContain(`--version ${version} --locked`);
});
