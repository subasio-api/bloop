#!/bin/sh
# Does a permission survive two updates? Needs scripts/mac-signing.sh setup
# first, and a person to allow it in System Settings.
#
#   sh scripts/mac-permission/try.sh 1     the first build; allow it
#   sh scripts/mac-permission/try.sh 2     an update; should say "allowed"
#   sh scripts/mac-permission/try.sh 3     another; should say "allowed"
#   sh scripts/mac-permission/try.sh done  remove the app and its permission
set -eu
cd "$(dirname "$0")"
ID=app.bloop.permission-test
APP="$HOME/Applications/Bloop Permission Test.app"
case "${1:-}" in
1 | 2 | 3) ;;
done)
  rm -rf "$APP"
  tccutil reset ScreenCapture "$ID"
  exit ;;
*) echo "Use 1, 2, 3 or done." >&2; exit 2 ;;
esac
IDENTITY="$(sh ../mac-signing.sh identity)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cat >"$APP/Contents/Info.plist" <<END
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>$ID</string>
<key>CFBundleName</key><string>Bloop Permission Test</string>
<key>CFBundleExecutable</key><string>test</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$1</string>
</dict></plist>
END
# Each build differs, as a real update does.
swiftc -O -module-name "Build$1" main.swift -o "$APP/Contents/MacOS/test"
codesign -f -s "$IDENTITY" --options runtime "$APP"
open -n "$APP"
