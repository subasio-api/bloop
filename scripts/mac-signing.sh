#!/bin/sh
# One signing certificate for every Mac build of Bloop, so that macOS sees an
# update as the same app and keeps the permissions it was given. Made on this
# Mac, free, and not known to Apple: the first-open warning stays.
#
#   scripts/mac-signing.sh setup BACKUP   make the certificate, once. The key
#                                         goes to the login keychain, and to the
#                                         file BACKUP locked with a passphrase
#                                         you type.
#   scripts/mac-signing.sh restore BACKUP put it on another Mac, or back
#   scripts/mac-signing.sh identity       print its fingerprint
#   scripts/mac-signing.sh build [...]    build Bloop signed with it; the rest
#                                         goes to `tauri build`
#
# Losing both the keychain and BACKUP means a new certificate, and every Mac
# asks for its permissions once more. Nothing here changes what this Mac
# trusts: codesign does not need that.
set -eu
umask 077
NAME="Bloop Signing"
KEYCHAIN="${BLOOP_SIGNING_KEYCHAIN:-$HOME/Library/Keychains/login.keychain-db}"
# The Mac's own: a keychain cannot read what newer ones write.
OPENSSL=/usr/bin/openssl
REPO="$(cd "$(dirname "$0")/.." && pwd -P)"

fail() { echo "$1" >&2; exit 1; }
[ "$(uname -s)" = Darwin ] || fail "This is for a Mac."

identities() {
  security find-identity -p codesigning "$KEYCHAIN" |
    sed -n "s/^ *[0-9]*) \([0-9A-F]\{40\}\) \"$NAME\".*/\1/p" | sort -u
}
identity() {
  found="$(identities)"
  [ -n "$found" ] || fail "No \"$NAME\" certificate. See scripts/mac-signing.sh."
  [ "$(echo "$found" | wc -l)" -eq 1 ] ||
    fail "More than one \"$NAME\" certificate. Remove the wrong one in Keychain Access."
  echo "$found"
}
none_yet() {
  [ -z "$(identities)" ] || fail "There is already a \"$NAME\" certificate: $(identities)"
}
workspace() {
  WORK="$(mktemp -d)"
  trap 'rm -rf "$WORK"' EXIT
  trap 'exit 1' INT TERM HUP
}
# The passphrase is typed into openssl itself. Only the self-test sets it.
locked() {
  if [ -n "${BLOOP_SIGNING_PASSPHRASE:-}" ]; then
    set -- "$@" -pass env:BLOOP_SIGNING_PASSPHRASE
  fi
  "$OPENSSL" enc -aes-256-cbc -pbkdf2 -iter 600000 "$@"
}
# Into the keychain, where only codesign may use it and nothing can export it.
keep() {
  ONCE="$("$OPENSSL" rand -hex 32)"
  export ONCE
  "$OPENSSL" pkcs12 -export -in "$1" -inkey "$1" -name "$NAME" \
    -out "$WORK/once.p12" -passout env:ONCE
  security import "$WORK/once.p12" -k "$KEYCHAIN" -P "$ONCE" -x \
    -T /usr/bin/codesign >/dev/null
}

case "${1:-}" in
setup)
  BACKUP="${2:-}"
  [ -n "$BACKUP" ] || fail "Say where the backup goes, outside this repository."
  [ ! -e "$BACKUP" ] || fail "$BACKUP already exists."
  FOLDER="$(cd "$(dirname "$BACKUP")" && pwd -P)" || fail "No such folder."
  case "$FOLDER/" in
  "$REPO"/*) fail "Keep the backup outside this repository." ;;
  esac
  none_yet
  workspace
  cat >"$WORK/request" <<END
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = $NAME
[use]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
END
  "$OPENSSL" req -x509 -newkey rsa:3072 -sha256 -nodes -days 7300 \
    -config "$WORK/request" -keyout "$WORK/key" -out "$WORK/cert" 2>/dev/null
  cat "$WORK/key" "$WORK/cert" >"$WORK/both"
  echo "Choose a passphrase for the backup and keep it in your password manager."
  locked -salt -in "$WORK/both" -out "$WORK/locked"
  echo "Type it once more, to check the backup opens."
  locked -d -in "$WORK/locked" | cmp -s - "$WORK/both" ||
    fail "The backup did not open. Nothing was kept."
  cp "$WORK/locked" "$BACKUP"
  keep "$WORK/both"
  echo "Made: $(identity)"
  echo "The first signed build asks to use the key: choose Always Allow."
  ;;
restore)
  [ -f "${2:-}" ] || fail "Name the backup file."
  none_yet
  workspace
  locked -d -in "$2" -out "$WORK/both" && grep -q "PRIVATE KEY" "$WORK/both" ||
    fail "The backup did not open."
  keep "$WORK/both"
  echo "Restored: $(identity)"
  ;;
identity) identity ;;
build)
  shift
  APPLE_SIGNING_IDENTITY="$(identity)"
  export APPLE_SIGNING_IDENTITY
  cd "$REPO"
  exec npm run tauri build -- "$@"
  ;;
*) fail "Use setup, restore, identity or build. See the top of this file." ;;
esac
