#!/usr/bin/env bash
# Puts the app's icons and a menu entry in this user's own folders, for the build in this folder
# (target/release/jukebox-desktop) as the packages put them for an installed one: the full icon as
# jukebox-desktop and the white one as jukebox-desktop-symbolic in ~/.local/share/icons/hicolor,
# and the packages' own entry, its Quit action with it, as
# ~/.local/share/applications/jukebox-desktop.desktop. On Wayland a window's icon in the taskbar
# and the window switcher is found by its app id, jukebox-desktop, in that entry: without it
# `cargo run` shows the system's own picture there. Run it once, by hand; it changes nothing
# else, and taking the three things out again undoes it.
#
#   bash scripts/install-icon.sh
#   bash scripts/install-icon.sh char-white-tam
#
# Given the name of a one-colour icon theme of the user's own (in ~/.local/share/icons), the app's
# mark goes into it too, drawn in the text colour as that theme's own icons are
# (packaging/icons/jukebox-desktop-mono.svg, traced from the phone's splash mark): the theme then
# shows the white mark, every other theme the full icon from hicolor.
set -euo pipefail

cd "$(dirname "$0")/.."
HERE="$(pwd)"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
ICONS="$DATA/icons/hicolor"

for size in 16 32 48 64 128 256 512; do
  install -Dm644 "packaging/icons/${size}x${size}.png" "$ICONS/${size}x${size}/apps/jukebox-desktop.png"
done
( cd packaging/icons/hicolor && find . -name '*.png' -exec install -Dm644 {} "$ICONS/{}" \; )

if [ -n "${1:-}" ]; then
  THEME="$DATA/icons/$1"
  [ -f "$THEME/index.theme" ] || { echo "No icon theme $1 in $DATA/icons" >&2; exit 1; }
  # Its own folder for icons added by hand where it has one (char-white's "ozel"), else apps/scalable.
  INTO="$THEME/apps/scalable"
  [ -d "$THEME/ozel" ] && INTO="$THEME/ozel"
  install -Dm644 packaging/icons/jukebox-desktop-mono.svg "$INTO/jukebox-desktop.svg"
  echo "The white mark in $INTO."
fi

install -d "$DATA/applications"
# The packages' own entry (packaging/jukebox-desktop.desktop, its Quit action with it), the program
# this folder's build.
sed "s|{{exec}}|$HERE/target/release/jukebox-desktop|g" packaging/jukebox-desktop.desktop > "$DATA/applications/jukebox-desktop.desktop"

command -v gtk-update-icon-cache > /dev/null && gtk-update-icon-cache -q -t "$ICONS" || true
command -v update-desktop-database > /dev/null && update-desktop-database -q "$DATA/applications" || true
echo "Icons in $ICONS, the entry in $DATA/applications/jukebox-desktop.desktop."
