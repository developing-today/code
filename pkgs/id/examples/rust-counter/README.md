# Rust counter world

A tiny pure Rust world program for `id`'s multiplayer service — the
F12.8 (#1065) twin of `../roc-counter`, built on the Rust guest SDK in
`../rust-world`. The host owns the authoritative state; guests send
`inc`, and every participant sees the returned `count=N` presentation.
It demonstrates the SDK's screen helper (the same boxed 20x3 screen
JSON as the Roc program), the `records` export, and snapshot/restore.

## Build

Requires the `wasm32-unknown-unknown` Rust target:

```sh
rustup target add wasm32-unknown-unknown
./build.sh        # cargo build --release --target wasm32-unknown-unknown
```

`build.sh` refreshes the checked-in `counter.wasm`, which the host's
F12.7 conformance suite (`pkgs/id/crates/id-worlds/src/sandbox.rs`) loads as the
`rust-counter` fixture — no Rust toolchain is needed to run the suite.

## Run a hosted world

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module counter.wasm
```

The module has no Wasm imports and exports the 14 core Plaza ABI v1
`plaza_*` functions plus `memory` (via `rust-world`'s `plaza_guest!`;
see `../roc-world/ABI.md`). It omits the two optional paired
guest-profile getters (`plaza_compiler_dialect_version`,
`plaza_state_codec_version`), so `sandbox.rs` (`validate_guest_profile`)
admits it under the legacy unprofiled rule. The Zig guest SDK and twin example
live in `../zig-sdk` and `../zig-counter` (#12596), and cross-guest host
execution is covered by `id-worlds`' `program_sdk_counter_parity` test.

Note: `restore` in source uses `plaza_sdk::text::trim` (ASCII whitespace,
matching `../zig-counter`); `../roc-counter` uses untrimmed `I64.from_str`.
Rebuilding `counter.wasm` requires `wasm32-unknown-unknown` (not present
in minimal Linux host environments; rebuild on Fleet CI or locally after
`rustup target add wasm32-unknown-unknown`).
