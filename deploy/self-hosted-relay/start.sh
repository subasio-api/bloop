#!/bin/sh
# Starts the relay, or says what is missing. Without its settings file iroh-relay
# would start with none: open to everybody.
set -eu
config=${1:-/etc/bloop-relay/iroh-relay.toml}
stop() {
  echo "The relay was not started: $1" >&2
  exit 1
}
[ -f "$config" ] || stop "there is no $config."
# Without comments, so that an example in one counts for nothing.
settings=$(sed 's/#.*//' "$config")
case $settings in
  *example.org*) stop "change the hostname and contact in iroh-relay.toml." ;;
esac
# Comments and spaces gone, a list with a device in it begins like this.
printf %s "$settings" | tr -d ' \t\r\n' |
  grep -Eq '\[access\]allowlist=\["[0-9a-z]{52,64}"' ||
  stop "paste the devices that may use it under [access] in iroh-relay.toml."
exec iroh-relay --config-path "$config"
