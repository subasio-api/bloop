#!/usr/bin/env bash
# Starts the built app on a screen that is not there: does it stay, show its window, close it,
# and offer its entry in the menu of files? Run: xvfb-run -a dbus-run-session -- sh this.
set -euo pipefail
app=$PWD/target/release/bloop-desktop
home=$(mktemp -d)
export HOME=$home XDG_DATA_HOME=$home/share XDG_CONFIG_HOME=$home/config XDG_CACHE_HOME=$home/cache
mkdir -p "$home/share" "$home/config" "$home/cache" "$home/Downloads"
"$app" --background > "$home/log" 2>&1 &
pid=$!
trap 'kill $pid 2>/dev/null || true' EXIT
fail() { echo "$1"; cat "$home/log"; exit 1; }
sleep 15
kill -0 $pid || fail "Error: it ended by itself"
spent() { awk '{print $14 + $15}' /proc/$pid/stat; }
before=$(spent)
sleep 30
after=$(spent)
echo "::notice title=Linux in the background::$(ps -o nlwp=,rss= -p $pid | awk '{print $1 " threads, " int($2 / 1024) " MB"}'), $(((after - before) * 20)) ms of the processor in a minute"
test -x "$home/share/nautilus/scripts/Send with Bloop" || fail "Error: no entry in the menu of files"
if xdotool search --onlyvisible --name '^Bloop$' > /dev/null 2>&1; then fail "Error: a window in the background"; fi
echo hello > "$home/a file.txt"
timeout 20 "$home/share/nautilus/scripts/Send with Bloop" "$home/a file.txt" || fail "Error: the second start did not hand over"
for _ in $(seq 40); do
  if window=$(xdotool search --onlyvisible --name '^Bloop$'); then break; fi
  sleep 0.5
done
[ -n "${window:-}" ] || fail "Error: no window"
sleep 5
import -window root "${1:-$home/shot.png}" || true
kill -0 $pid || fail "Error: it ended with the window"
echo "::notice title=Linux window::The window opens when files are handed over"
