#!/usr/bin/env bash
# Writes THIRD_PARTY_LICENSES.txt: every crate built into the app and its licence's text, read by
# cargo-about from Cargo.lock (cargo install cargo-about --locked --features cli). Run after a
# dependency is added or updated; a licence about.toml does not list stops it. A minute or two.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo about generate --locked --fail --manifest-path crates/app/Cargo.toml -c about.toml \
  scripts/licences.hbs -o THIRD_PARTY_LICENSES.txt
