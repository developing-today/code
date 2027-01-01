#!/bin/sh
# Build the Rust counter guest and refresh the checked-in module the
# host conformance suite loads. Requires the wasm32-unknown-unknown
# target (rustup target add wasm32-unknown-unknown).
# ABI reference: builds `./src/lib.rs` (via `../rust-world/src/lib.rs`) into
# an import-free `wasm32-unknown-unknown` module (`counter.wasm`) implementing
# Plaza ABI v1 in `../roc-world/ABI.md` (`plaza_abi_version() -> 1`).
set -eu
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/rust_counter.wasm" counter.wasm
echo "wrote counter.wasm"
