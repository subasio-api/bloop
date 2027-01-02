// What a release's page says. `mac` is false for one that has no Mac build yet.
import { readFileSync } from "node:fs";

export function releaseNotes(version, mac) {
  const changes = JSON.parse(readFileSync("ui/changes.json", "utf8"));
  const forMac = mac
    ? `- **Apple silicon Mac** — Download Bloop_${version}_aarch64.dmg and drag Bloop into Applications.`
    : "- **Apple silicon Mac** — This version has no Mac build yet: it has to be signed with Bloop's certificate on the Mac that holds it. Until then [1.0.3](https://github.com/subasio-api/bloop/releases/tag/v1.0.3) is the newest for a Mac, and it works with this version.";
  return `## Install Bloop

${forMac}
- **Windows x64** — Download Bloop_${version}_x64-setup.exe. An MSI is also available for managed installs.
- **Linux x64** — Download Bloop_${version}_amd64.AppImage, allow it to run as a program and open it; it updates itself. Or install the .deb. Made on Ubuntu 24.04, so it needs a system about that new. New in this version and only checked automatically. Windows and screens can’t be shown or used from it yet.

Quit any older copy from the tray before replacing it. Versions through 0.3.0 need a manual install. Starting with 0.4.0, Bloop checks for signed updates in normal mode and installs a ready update. The installers have no Apple notarization or Windows publisher certificate. Check SHA256SUMS.txt before opening. The .sig files and latest.json are for the updater.

## Changes

${changes.map((c) => "- " + c).join("\n")}

The phone app is at https://subasio-api.github.io/bloop/ and needs no account. Its transfers are end-to-end encrypted.

Use phone sharing without internet only on trusted Wi-Fi. It uses unencrypted HTTP and remains active when the window closes. Use Stop sharing to revoke the link.
`;
}
if (process.argv[2] === "without-mac") {
  const { version } = JSON.parse(readFileSync("src-tauri/tauri.conf.json"));
  process.stdout.write(releaseNotes(version, false));
}
