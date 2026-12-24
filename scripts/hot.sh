#!/usr/bin/env bash
# The quick way to look at a change while it is being made ("we must make this
# faster"): the app built in the hot profile (Cargo.toml) with Slint's live preview, so that it
# reads the .slint files as it opens. A change to how something looks needs no build; one to the
# app's Rust is built again in seconds (9 s for the logic, 7 for the window's side, where
# the release build took 81 and 33, and 160 and 9 GB for any .slint change). The first build in a
# target folder takes some four minutes, once.
#
#   scripts/hot.sh                      builds it, says where it is
#   scripts/hot.sh <command> [args…]    builds it, then runs the command with JUKEBOX_BIN set to it:
#   scripts/hot.sh scripts/snapshots.sh target/snapshots dark
#   scripts/hot.sh env JUKEBOX_TAB=0 JUKEBOX_SNAPSHOT=/tmp/x.png ./target/hot/hot/jukebox-desktop
#
# What it draws is what the release build draws (147 pixels apart in a whole window, the
# clock). It is not what is measured: memory, frame times and the headless tests are the release
# build's, once, at the end. The interpreter may say more than the compiler
# about a .slint file; the release build has the last word.
set -euo pipefail
cd "$(dirname "$0")/.."
SLINT_LIVE_PREVIEW=1 cargo build -q --profile hot -p jukebox-desktop --features hot --target-dir target/hot
export JUKEBOX_BIN="$PWD/target/hot/hot/jukebox-desktop"
if [ $# -eq 0 ]; then
  echo "$JUKEBOX_BIN"
else
  exec "$@"
fi
