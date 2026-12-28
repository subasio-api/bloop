// Keeps the names of folders on the building computer out of what is shared.
// Rust writes the full path of every source file into its messages, and so do
// the C libraries built with it, such as the one for voices.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { homedir } from "node:os";

/** The environment for a build that names no folder of this computer. */
export function cleanBuildEnv(env = process.env) {
  const home = homedir();
  const sysroot = execFileSync("rustc", ["--print", "sysroot"], {
    encoding: "utf8",
  }).trim();
  // The last match wins, so the wider folder comes first.
  const folders = [
    [home, "/home"],
    [env.CARGO_HOME || `${home}/.cargo`, "/cargo"],
    [sysroot, "/rust"],
    [process.cwd(), "/bloop"],
  ];
  const flags = folders.map(
    ([from, to]) => `--remap-path-prefix=${from}=${to}`,
  );
  const c = folders.map(([from, to]) => `-ffile-prefix-map=${from}=${to}`);
  const also = (name) => [env[name], ...c].filter(Boolean).join(" ");
  // This form allows spaces in a path. It replaces RUSTFLAGS, so keep those.
  const given = env.CARGO_ENCODED_RUSTFLAGS
    ? env.CARGO_ENCODED_RUSTFLAGS.split("\x1f")
    : (env.RUSTFLAGS ?? "").split(/\s+/).filter(Boolean);
  return {
    ...env,
    CARGO_ENCODED_RUSTFLAGS: [...given, ...flags].join("\x1f"),
    CFLAGS: also("CFLAGS"),
    CXXFLAGS: also("CXXFLAGS"),
  };
}

/** Does this file name the home folder of whoever built it? */
export const namesHome = (file, home = homedir()) =>
  readFileSync(file).includes(Buffer.from(`${home}/`));
