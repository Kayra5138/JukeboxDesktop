#!/usr/bin/env bash
# The app's memory on every tab and the Recap in a few themes, and a failure where any is over
# the budget: a tab that draws something big (Settings drawing five whole photographs: 830 MB)
# is seen at once, not when someone happens to look. Each cell is what the
# process holds once the tab has settled, which must be under the budget, then the most it held on
# the way (VmHWM) in brackets: a moment's work that is let go of again (a recap made, some twenty
# megabytes for a tenth of a second), to be watched rather than held to it.
#
#   scripts/memory.sh [--fresh] [--tab <tab>[,<tab>…]] [budget in MB, 300 by default] [theme …]
#   scripts/memory.sh --hidden [budget] [theme …]
#
# Themes: glass frost light dark. Tabs: library lists search stats settings recap, all by default.
# Each cell is a run of the app of some seven seconds: the whole table is 24 of them, three minutes.
# While a change is being made, measure the tab it touches in the theme it costs most in
# (`--tab library 300 glass`, seven seconds); the whole table once, at the end:
# measured whole at every step, half of a change's time goes to it.
#
# --hidden measures the app closed into the tray (src/tray, JUKEBOX_HIDDEN): the Library shown,
# then the window closed as its close button closes it, what the process holds three seconds on.
#
# Never the user's own data: the runs keep theirs in JUKEBOX_DATA_DIR where it is given, else in a
# folder of their own, thrown away after. Warm (by default), that folder is read once before the
# runs, as an app opened a second time finds its library and covers made. --fresh gives every run
# a new, empty folder: the first run after an install, the library read and every cover made as
# the window opens (347 MB on Library in glass, 277 warm). With
# JUKEBOX_IMPORT=<backup.zip> a backup is brought into each folder first, for the covers the app
# holds and the listening the Recap and Lists are made of.
set -euo pipefail

cd "$(dirname "$0")/.."
FRESH=0
HIDDEN=0
TABS=(library lists search stats settings recap)
while [ $# -gt 0 ]; do
  case "$1" in
    --fresh) FRESH=1 ;;
    --hidden) HIDDEN=1 ;;
    --tab) IFS=, read -r -a TABS <<< "${2:?--tab wants a tab: library lists search stats settings recap}"; shift ;;
    *) break ;;
  esac
  shift
done
BUDGET="${1:-300}"
shift || true
THEMES=("${@:-glass frost light dark}")
read -r -a THEMES <<< "${THEMES[*]}"

# The app to run: the release build, or the one JUKEBOX_BIN names (scripts/hot.sh gives its own).
BIN="${JUKEBOX_BIN:-}"
if [ -z "$BIN" ]; then
  cargo build --release -q
  BIN=./target/release/jukebox-desktop
fi

OWN=$(mktemp -d "${TMPDIR:-/tmp}/jukebox-memory.XXXXXX")
trap 'rm -rf "${OWN:?}"' EXIT

# The warm folder, read once (and given the backup) before it is measured.
WARM="${JUKEBOX_DATA_DIR:-$OWN/warm}"
if [ "$FRESH" = 0 ] && [ ! -e "$WARM/jukebox.db" ]; then
  mkdir -p "$WARM"
  JUKEBOX_DATA_DIR="$WARM" JUKEBOX_BENCH=2 "$BIN" >/dev/null 2>&1
fi

# One run of [tab], with the Recap open at its first card where [recap] is 1: "settled peak".
measure() {
  local theme=$1 tab=$2 recap=$3 data line
  local extra=()
  if [ "$FRESH" = 1 ]; then
    data=$(mktemp -d "$OWN/fresh.XXXXXX")
  else
    data="$WARM"
    # The warm folder holds the backup already.
    extra+=(-u JUKEBOX_IMPORT)
  fi
  if [ "$recap" = 1 ]; then extra+=(JUKEBOX_RECAP=0); fi
  line=$(env "${extra[@]}" JUKEBOX_DATA_DIR="$data" JUKEBOX_THEME="$theme" JUKEBOX_TAB="$tab" JUKEBOX_BENCH=2 \
    "$BIN" 2>/dev/null | grep -o 'RSS [0-9]* MB · PSS [0-9]* MB · peak [0-9]*' | tail -1 || true)
  if [ "$FRESH" = 1 ]; then rm -rf "${data:?}"; fi
  echo "$(cut -d' ' -f2 <<< "$line") $(cut -d' ' -f10 <<< "$line")"
}

if [ "$HIDDEN" = 1 ]; then
  over=0
  echo "warm runs, in $WARM: the Library shown, then closed into the tray"
  printf '%-8s %11s %11s   (RSS MB, PSS MB)\n' theme shown hidden
  for theme in "${THEMES[@]}"; do
    out=$(env -u JUKEBOX_IMPORT JUKEBOX_DATA_DIR="$WARM" JUKEBOX_THEME="$theme" JUKEBOX_HIDDEN=4 "$BIN" 2>/dev/null || true)
    shown=$(grep '^shown:' <<< "$out" | grep -o 'RSS [0-9]* MB · PSS [0-9]*' | awk '{print $2 "/" $6}')
    hidden=$(grep '^hidden:' <<< "$out" | grep -o 'RSS [0-9]* MB · PSS [0-9]*' | awk '{print $2 "/" $6}')
    printf '%-8s %11s %11s\n' "$theme" "${shown:-?}" "${hidden:-?}"
    if [ "${hidden%%/*}" -gt "$BUDGET" ] 2>/dev/null; then over=1; fi
  done
  if [ "$over" = 1 ]; then echo "over the budget of $BUDGET MB" >&2; exit 1; fi
  exit 0
fi

over=0
if [ "$FRESH" = 1 ]; then echo "first runs, each in a new data folder"; else echo "warm runs, in $WARM"; fi
printf '%-8s' theme
for tab in "${TABS[@]}"; do printf ' %11s' "${tab^}"; done
printf '   (RSS MB settled, peak)\n'
for theme in "${THEMES[@]}"; do
  printf '%-8s' "$theme"
  for tab in "${TABS[@]}"; do
    # The tabs by the rail's index (Search is 4, third), the Recap over Stats.
    case "$tab" in
      library) cell=$(measure "$theme" 0 0) ;;
      lists) cell=$(measure "$theme" 1 0) ;;
      search) cell=$(measure "$theme" 4 0) ;;
      stats) cell=$(measure "$theme" 2 0) ;;
      settings) cell=$(measure "$theme" 3 0) ;;
      recap) cell=$(measure "$theme" 2 1) ;;
      *) echo "no tab called $tab: library lists search stats settings recap" >&2; exit 2 ;;
    esac
    read -r settled peak <<< "$cell"
    printf ' %11s' "${settled:-?} (${peak:-?})"
    if [ "${settled:-0}" -gt "$BUDGET" ]; then over=1; fi
  done
  printf '\n'
done
if [ "$over" = 1 ]; then
  echo "over the budget of $BUDGET MB" >&2
  exit 1
fi
