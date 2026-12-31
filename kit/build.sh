#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Builds the add-ons in examples/ and puts each into a folder that can be used:  bash kit/build.sh FOLDER
# Needs Rust for WebAssembly. On Arch: pacman -S rust-wasm. With rustup: rustup target add wasm32-unknown-unknown
set -euo pipefail
to=${1:?Say where to put them}
here=$(cd "$(dirname "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$here/target}/kit
cargo build --release --locked --target wasm32-unknown-unknown --target-dir "$target" --manifest-path "$here/Cargo.toml" --workspace --lib
for a in "$here"/examples/*/; do
  name=$(basename "$a")
  install -Dm644 "$a/addon.kdl" "$to/$name/addon.kdl"
  install -Dm644 "$target/wasm32-unknown-unknown/release/${name//-/_}.wasm" "$to/$name/addon.wasm"
done
