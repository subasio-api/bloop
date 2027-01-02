#!/bin/sh
# What building and trying the app on Ubuntu needs.
set -eu
sudo apt-get update
sudo apt-get install -y libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev \
  libasound2-dev libxdo-dev libdbus-1-dev patchelf xvfb dbus-x11 xdotool imagemagick file
