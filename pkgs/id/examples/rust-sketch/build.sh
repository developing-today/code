#!/bin/sh
# Build the Rust sketch guest and refresh the checked-in module the
# host conformance suite loads. Requires the wasm32-unknown-unknown
# target (rustup target add wasm32-unknown-unknown).
# ABI contract: ../roc-world/ABI.md (Plaza ABI v1: import-free wasm32 guest,
# linear memory + plaza_* exports, plaza_abi_version() -> 1) via ../rust-world.
set -eu
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/rust_sketch.wasm sketch.wasm
echo "wrote sketch.wasm"
