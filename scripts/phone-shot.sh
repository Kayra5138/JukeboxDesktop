#!/usr/bin/env bash
# The phone's screen beside the desktop's window at the same scale, to see how far the desktop
# is from the phone's look : a point of the phone and a pixel of the desktop drawn
# the same size. The pictures can hold what is on the phone, so they are
# to be deleted when looked at.
#
#   scripts/phone-shot.sh [theme] [roundness]    (glass rounder by default; set the phone the same)
set -euo pipefail

cd "$(dirname "$0")/.."
THEME="${1:-glass}"
ROUND="${2:-rounder}"
OUT=target/phone
mkdir -p "$OUT"
DEVICE="${PHONE:-$(adb devices | awk 'NR > 1 && $2 == "device" { print $1; exit }')}"
# The density the phone draws at: its override where there is one, the last line either way.
DENSITY=$(adb -s "$DEVICE" shell wm density | tail -1 | awk '{ print $NF }' | tr -d '\r')

adb -s "$DEVICE" exec-out screencap -p > "$OUT/phone.png"
cargo build --release -q
JUKEBOX_THEME="$THEME" JUKEBOX_ROUNDNESS="$ROUND" JUKEBOX_BENCH=3.2 JUKEBOX_SNAPSHOT_AT=3.0 \
  JUKEBOX_SNAPSHOT="$OUT/desktop.png" ./target/release/jukebox-desktop >/dev/null 2>&1
# The phone halved, the desktop grown to match: density / 160 points to a pixel, halved.
SCALE=$(awk -v d="$DENSITY" 'BEGIN { printf "%.1f", d / 160 / 2 * 100 }')
magick "$OUT/phone.png" -resize 50% "$OUT/phone-half.png"
magick "$OUT/desktop.png" -resize "${SCALE}%" "$OUT/desktop-scaled.png"
magick "$OUT/phone-half.png" "$OUT/desktop-scaled.png" -background black -gravity north +append "$OUT/side-by-side.png"
echo "$OUT/side-by-side.png (density $DENSITY, desktop at $SCALE%)"
