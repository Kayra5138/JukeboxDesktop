#!/usr/bin/env bash
# Every tab in a few themes, drawn by the app itself (JUKEBOX_SNAPSHOT), never taken from the
# screen, and laid out on one sheet: what to look at after changing a building block, since a
# block is drawn on every page that uses it.
#
#   scripts/snapshots.sh [folder] [theme …]     (glass frost light dark by default)
set -euo pipefail

cd "$(dirname "$0")/.."
OUT="${1:-target/snapshots}"
shift || true
THEMES=("${@:-glass frost light dark}")
read -r -a THEMES <<< "${THEMES[*]}"

# The app to run: the release build, or the one JUKEBOX_BIN names (scripts/hot.sh gives its own).
BIN="${JUKEBOX_BIN:-}"
if [ -z "$BIN" ]; then
  cargo build --release -q
  BIN=./target/release/jukebox-desktop
fi
mkdir -p "$OUT"
rows=()
for theme in "${THEMES[@]}"; do
  row=()
  # In the rail's order: Search (4) third. Its results are a recorded answer, its second row's
  # download drawn under way; nothing is asked of YouTube.
  for tab in 0 1 4 2 3; do
    file="$OUT/$theme-$tab.png"
    search=()
    if [ "$tab" = 4 ]; then search=(JUKEBOX_SEARCH=data/youtube/search.json JUKEBOX_SEARCH_PROGRESS=1,41); fi
    env "${search[@]}" JUKEBOX_PLACEHOLDER=1 JUKEBOX_THEME="$theme" JUKEBOX_TAB="$tab" JUKEBOX_SNAPSHOT="$file" "$BIN" >/dev/null
    row+=("$file")
  done
  magick "${row[@]}" -resize 50% +append "$OUT/row-$theme.png"
  rows+=("$OUT/row-$theme.png")
done
magick "${rows[@]}" -append "$OUT/sheet.png"
echo "$OUT/sheet.png"
