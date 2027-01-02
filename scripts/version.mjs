// Every place that names the version of Bloop, so a release changes them all.
export const VERSION_FILES = [
  "src-tauri/tauri.conf.json",
  "src-tauri/test.conf.json",
  "src-tauri/Cargo.toml",
  "Cargo.lock",
  "crates/protocol/src/more.rs",
];

const swap = (text, pattern, version, path) => {
  if (!pattern.test(text)) throw new Error(`No version found in ${path}`);
  return text.replace(pattern, (_, before, after) => before + version + after);
};

/** The new text of each file for `version`. `read` gives the text of one. */
export function bumped(read, version) {
  return Object.fromEntries(
    VERSION_FILES.map((path) => {
      const text = read(path);
      if (path.endsWith(".json")) {
        const config = JSON.parse(text);
        config.version = version;
        // Only a candidate needs a separate numeric MSI version.
        const wix = config.bundle?.windows?.wix;
        if (wix) delete wix.version;
        return [path, `${JSON.stringify(config, null, 2)}\n`];
      }
      const pattern = {
        "src-tauri/Cargo.toml": /^(version = ")[^"]+(")$/m,
        "Cargo.lock":
          /(\[\[package\]\]\r?\nname = "bloop-desktop"\r?\nversion = ")[^"]+(")/,
        "crates/protocol/src/more.rs":
          /^(pub const RELEASE: &str = ")[^"]+(";)$/m,
      }[path];
      return [path, swap(text, pattern, version, path)];
    }),
  );
}
