#!/usr/bin/env bash
# Fetches the three Slint crates the glass's lens is patched into (see patches/README.md)
# from crates.io into vendor/ and applies the patch. Run once after cloning, and again
# with SLINT set to the new version when Slint is updated.
#
# Runs as it is on Linux, on macOS and in Git Bash on Windows (the build workflow runs it on all
# three): tar is told to read the crate from its input, which macOS's tar does not take for
# granted, and only GNU patch is asked to leave no backups, an option macOS's patch lacks.
set -euo pipefail

SLINT="${SLINT:-1.19.1}"
cd "$(dirname "$0")/.."
VENDOR="$PWD/vendor"

rm -rf "${VENDOR:?}"
mkdir -p "$VENDOR"
for crate in i-slint-compiler i-slint-core i-slint-renderer-skia; do
  curl -sSfL "https://static.crates.io/crates/$crate/$crate-$SLINT.crate" | tar -xz -f - -C "$VENDOR"
  mv "$VENDOR/$crate-$SLINT" "$VENDOR/$crate"
done
# The media controls, which publish no desktop entry of their own and no shuffle or repeat on Linux
# (patches/souvlaki-desktop-entry.patch, patches/souvlaki-shuffle-loop.patch).
SOUVLAKI=0.9.3
curl -sSfL "https://static.crates.io/crates/souvlaki/souvlaki-$SOUVLAKI.crate" | tar -xz -f - -C "$VENDOR"
mv "$VENDOR/souvlaki-$SOUVLAKI" "$VENDOR/souvlaki"
# The translation engine, whose newest release still asks for a ruzstd that a small file can make
# take gigabytes (patches/fxtranslate-ruzstd.patch).
FXTRANSLATE=0.5.1
curl -sSfL "https://static.crates.io/crates/fxtranslate/fxtranslate-$FXTRANSLATE.crate" | tar -xz -f - -C "$VENDOR"
mv "$VENDOR/fxtranslate-$FXTRANSLATE" "$VENDOR/fxtranslate"
quiet=""
if patch --version 2>/dev/null | grep -q GNU; then
  quiet=--no-backup-if-mismatch
fi
for change in patches/*.patch; do
  patch -d "$VENDOR" -p1 $quiet < "$change"
done
echo "Slint $SLINT is in vendor/ with the lens and the app's other changes (patches/)."
