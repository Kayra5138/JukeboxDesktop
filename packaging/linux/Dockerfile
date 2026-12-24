# Where Linux's packages are built (scripts/package-linux.sh): a program asks for at least the glibc
# it was built with, so it is built on an old one (2.35), to open on Ubuntu 22.04, Debian 12 and
# everything newer.
FROM ubuntu:22.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      build-essential clang libclang-dev cmake pkg-config curl ca-certificates git python3 file \
      libdbus-1-dev libxkbcommon-dev libfontconfig1-dev libfreetype-dev libasound2-dev \
      libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev libssl-dev \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable \
 && cargo install cargo-packager --locked --version 0.11.8 \
 && rm -rf /opt/cargo/registry
