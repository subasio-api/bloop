#!/bin/sh
# Checks scripts/mac-signing.sh without touching this Mac's own keychains: it
# works in a home folder and a keychain of its own, and removes both.
# Three builds stand for a release and two updates.
set -eu
umask 077
HERE="$(cd "$(dirname "$0")" && pwd -P)"
fail() { echo "FAILED: $1" >&2; exit 1; }
BEFORE="$(security list-keychains)"
REAL="$HOME"
T="$(mktemp -d)"
K="$T/home/Library/Keychains/test.keychain-db"
finish() {
  HOME="$T/home" security delete-keychain "$K" 2>/dev/null || true
  rm -rf "$T"
}
trap finish EXIT
trap 'exit 1' INT TERM HUP

export HOME="$T/home" BLOOP_SIGNING_KEYCHAIN="$K" BLOOP_SIGNING_PASSPHRASE="only a test"
mkdir -p "$HOME/Library/Preferences" "$HOME/Library/Keychains"
new_keychain() {
  security create-keychain -p test "$K"
  security unlock-keychain -p test "$K"
  security list-keychains -d user -s "$K"
}
allow() {
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k test "$K" >/dev/null
}
signing() { sh "$HERE/mac-signing.sh" "$@"; }
rule() { codesign -d -r- "$1" 2>/dev/null | sed 's/^# //;s/^designated => //'; }

new_keychain
[ "$(HOME="$REAL" security list-keychains)" = "$BEFORE" ] || fail "this Mac's keychain list changed"
! signing identity 2>/dev/null || fail "found a certificate before there was one"
! signing setup "$HERE/backup" 2>/dev/null || fail "a backup inside the repository"
signing setup "$T/backup" >/dev/null
! grep -q "PRIVATE KEY" "$T/backup" || fail "the backup is not locked"
! signing setup "$T/other" 2>/dev/null || fail "a second certificate"
allow
ID="$(signing identity)"

echo 'int main(void){return BUILD;}' >"$T/a.c"
for n in 1 2 3; do
  cc -DBUILD=$n "$T/a.c" -o "$T/app$n"
  cp "$T/app$n" "$T/plain$n"
done
for n in 1 2; do
  codesign -f -s "$ID" -i test.bloop --options runtime "$T/app$n" 2>/dev/null
  codesign -f -s - -i test.bloop "$T/plain$n" 2>/dev/null
done

# The second update is signed on "another Mac", from the backup.
security delete-keychain "$K"
new_keychain
! (BLOOP_SIGNING_PASSPHRASE=wrong; signing restore "$T/backup") >/dev/null 2>&1 || fail "opened with a wrong passphrase"
signing restore "$T/backup" >/dev/null
allow
[ "$(signing identity)" = "$ID" ] || fail "the restored certificate differs"
codesign -f -s "$ID" -i test.bloop --options runtime "$T/app3" 2>/dev/null

FIRST="$(rule "$T/app1")"
for n in 2 3; do
  codesign --verify --strict -R="$FIRST" "$T/app$n" || fail "build $n is another app to macOS"
done
# The same check does tell apps apart: without the certificate every build is new.
! codesign --verify -R="$(rule "$T/plain1")" "$T/plain2" 2>/dev/null || fail "the check proves nothing"
echo "Mac signing: two updates keep the identity of the first build, backup included."
