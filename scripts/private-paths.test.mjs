// node --test scripts/private-paths.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { cleanBuildEnv, namesHome } from "./private-paths.mjs";

test("C code that names its own file does not name the home folder", () => {
  const home = mkdtempSync(join(homedir(), ".bloop-paths-"));
  const out = mkdtempSync(join(tmpdir(), "bloop-paths-"));
  try {
    const source = join(home, "a.c");
    writeFileSync(source, "const char *where(void) { return __FILE__; }\n");
    const build = (flags) => {
      const object = join(out, "a.o");
      execFileSync("cc", [...flags, "-c", source, "-o", object]);
      return namesHome(object);
    };
    assert(build([]), "the check sees a path that is there");
    const flags = (cleanBuildEnv().CFLAGS ?? "").split(" ").filter(Boolean);
    assert(!build(flags), "the path is still in the program");
  } finally {
    rmSync(home, { recursive: true });
    rmSync(out, { recursive: true });
  }
});
