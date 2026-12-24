#!/usr/bin/env bash
# Linux's packages, an AppImage and a .deb, made on this machine in a container of Ubuntu 22.04
# (packaging/linux/Dockerfile says why) and left in target/packages. --test runs every test
# there too. Needs Docker running, and scripts/vendor-slint.sh run once.
#
# The container is held to half the processors and 15 GB: Docker's work is not this shell's, and
# no limit set on the shell reaches it.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -d vendor ] || { echo "Run scripts/vendor-slint.sh first." >&2; exit 1; }
docker info >/dev/null 2>&1 || { echo "Docker is not running: sudo systemctl start docker" >&2; exit 1; }

half=$(( ($(nproc --all) + 1) / 2 ))
limits=(--cpus "$half" --memory 15g --memory-swap 19g)
work="cargo packager --profile dist"
if [ "${1:-}" = "--test" ]; then work="cargo test --profile dist --locked --no-fail-fast && $work"; fi

docker build --cpu-period 100000 --cpu-quota $((half * 100000)) --memory 15g -t jukebox-linux packaging/linux
mkdir -p target/linux/home target/linux/cargo
# This machine's own .cargo/config.toml names a compiler wrapper that is not in there: none.
docker run --rm "${limits[@]}" --user "$(id -u):$(id -g)" -v "$PWD:/src" -w /src \
  -e HOME=/src/target/linux/home -e CARGO_HOME=/src/target/linux/cargo \
  -e CARGO_TARGET_DIR=/src/target/linux -e CARGO_BUILD_RUSTC_WRAPPER= -e CARGO_BUILD_JOBS=8 \
  -e APPIMAGE_EXTRACT_AND_RUN=1 -e NO_STRIP=1 jukebox-linux bash -c "$work"
ls -lh target/packages/
