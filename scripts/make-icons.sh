#!/usr/bin/env bash
# Makes the desktop's icons in packaging/icons/ from the Android app's own: the 1024 px
# picture app.json names as its "icon" (assets/images/icon.png in the Android repo), the one
# the phone's launcher icons were made from; and a white one on nothing from the layer app.json
# names as its "monochromeImage" (assets/images/android-icon-monochrome.png), the jukebox
# Android tints for its themed icons. Run again when those pictures change:
#
#   bash scripts/make-icons.sh [path to the Android repo, ../jukebox by default]
#
# Writes the square PNGs Linux puts in the hicolor icon theme, icon.ico for Windows (the
# installer and the .exe) and icon.icns for macOS; and the white one, under its own icon name
# (jukebox-desktop-symbolic) in hicolor's own folders, packaging/icons/hicolor/, which the
# packages install as they are, for a panel or a launcher to be given in place of the full one.
# Needs ImageMagick 7 (`magick`); the .icns is put together here, as ImageMagick does not write
# one: a header and the PNGs, each under the four letters macOS knows its size by.
set -euo pipefail

cd "$(dirname "$0")/.."
ANDROID="${1:-../jukebox}"
SOURCE="$ANDROID/assets/images/icon.png"
MONOCHROME="$ANDROID/assets/images/android-icon-monochrome.png"
OUT="packaging/icons"

for picture in "$SOURCE" "$MONOCHROME"; do
  if [[ ! -f "$picture" ]]; then
    echo "No $picture: give the Android repo's path." >&2
    exit 1
  fi
done
mkdir -p "$OUT"

# -strip and no time chunks, so that the same picture makes the same files every time.
png() {
  magick "$SOURCE" -resize "$1x$1" -strip -define png:exclude-chunks=date,time "$OUT/$1x$1.png"
}
for size in 16 32 48 64 128 256 512 1024; do
  png "$size"
done

magick "$SOURCE" -strip -define icon:auto-resize=256,128,64,48,32,24,16 "$OUT/icon.ico"

# A big-endian 32-bit number, as the .icns format writes its lengths.
be32() {
  printf "\\x$(printf %02x $(($1 >> 24 & 255)))\\x$(printf %02x $(($1 >> 16 & 255)))"
  printf "\\x$(printf %02x $(($1 >> 8 & 255)))\\x$(printf %02x $(($1 & 255)))"
}
# The PNG kinds of an .icns: its four letters and the picture's size in pixels.
ICNS_PARTS=("icp4 16" "icp5 32" "ic11 32" "icp6 64" "ic12 64" "ic07 128" "ic08 256" "ic13 256"
  "ic09 512" "ic14 512" "ic10 1024")
total=8
for part in "${ICNS_PARTS[@]}"; do
  set -- $part
  total=$((total + 8 + $(wc -c < "$OUT/$2x$2.png")))
done
{
  printf icns
  be32 "$total"
  for part in "${ICNS_PARTS[@]}"; do
    set -- $part
    printf %s "$1"
    be32 $((8 + $(wc -c < "$OUT/$2x$2.png")))
    cat "$OUT/$2x$2.png"
  done
} > "$OUT/icon.icns"

# The white one. Android's layer is a 108 dp square whose jukebox keeps to the middle, as an
# adaptive icon's must: it is cut to a square around the jukebox that leaves it as much of the
# square as the full icon's jukebox has (about three quarters of its height), and every pixel
# made white, the layer's own transparency kept. The jukebox is some 180 of the layer's 432
# pixels, so the white one is made up to 256 and no larger, where it would only be blurred.
SYMBOLIC="jukebox-desktop-symbolic"
for size in 16 24 32 48 64 128 256; do
  mkdir -p "$OUT/hicolor/${size}x${size}/apps"
  magick "$MONOCHROME" -gravity center -crop 246x246+0+0 +repage -channel RGB -evaluate set 100% +channel \
    -resize "${size}x${size}" -strip -define png:exclude-chunks=date,time \
    "$OUT/hicolor/${size}x${size}/apps/$SYMBOLIC.png"
done

echo "Icons from $SOURCE and $MONOCHROME are in $OUT/."
