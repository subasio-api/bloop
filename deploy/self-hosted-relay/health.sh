#!/bin/sh
# Healthy means: it answers over HTTPS, with a certificate that is good for its
# name today. Asked on this server itself, so that a home router that cannot
# reach its own outside address does not matter.
set -eu
config=${1:-/etc/bloop-relay/iroh-relay.toml}
port=${2:-443}
name=$(sed -n 's/^hostname *= *"\([^"]*\)".*/\1/p' "$config")
exec curl -fsS -o /dev/null --max-time 8 \
  --resolve "$name:$port:127.0.0.1" "https://$name:$port/healthz"
