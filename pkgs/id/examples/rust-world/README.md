# Plaza guest SDK for Rust

The Rust half of F12.8 (#1065): a guest SDK for `wasm32-unknown-unknown`
with `screen`, `json`, `grid`, `cap` (and `text`) helpers equal to the
Roc platform libraries in `../roc-world`, plus the export plumbing that
turns a pure Rust program into an import-free Plaza ABI v1 world
module (the contract in [`../roc-world/ABI.md`](../roc-world/ABI.md),
with `cap` / `wants` / `plaza_wants` governed by
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and
[`ABI.md#capability-protocol`](../roc-world/ABI.md#capability-protocol)).

A guest is a `cdylib` crate that implements `plaza_sdk::World`
(`init` / `update` / `view`, with optional `layout` / `records` /
`wants` / `snapshot` / `restore`) and invokes `plaza_sdk::plaza_guest!`
once. The macro emits the 14 core `plaza_*` exports (`plaza_abi_version`,
`plaza_alloc`, `plaza_free`, `plaza_init`, `plaza_update`, `plaza_view`,
`plaza_layout`, `plaza_records`, `plaza_wants`, `plaza_snapshot`,
`plaza_restore`, `plaza_out_len`, `plaza_error_ptr`, `plaza_error_len`)
with the ABI's exact signatures (omitting the optional paired
`plaza_compiler_dialect_version` / `plaza_state_codec_version` getters
in the 16-export `../roc-world/ABI.md` contract); the model is an opaque pointer the host passes
back, outputs go through the one shared output slot, and host inputs
arrive in `plaza_alloc` memory the host frees with `plaza_free`.

`../rust-counter` is the baseline playable example built on this SDK — the Rust
twin of `../roc-counter`, with the same events, screen, records, and
snapshot text, and its checked-in module runs in the host's F12.7
conformance suite (`pkgs/id/crates/id-worlds/src/sandbox.rs`). Four
additional playable Rust guest crates in `pkgs/id/examples/` also depend on
`plaza-sdk` (`path = "../rust-world"`): `../rust-cells`, `../rust-orbit`,
`../rust-colony`, and `../rust-sketch`.

## Tests

Run `cargo test` in `pkgs/id/examples/rust-world` (also covered by
`just test-rust-examples` from `pkgs/id`) to execute 12 unit tests (`#[test]`
in `src/`) and 6 contract integration tests across three suites:
`tests/cap_contract.rs` (2), `tests/grid_screen_contract.rs` (2), and
`tests/json_text_contract.rs` (2).

## Component model / WIT

F12.8 also asks for a Wasm component-model / WIT evaluation. That
decision is **not** taken here: it is a user-owned direction for #1065
(recorded on the issue), and this SDK deliberately targets the landed
ABI v1 module contract so the Rust SDK is usable today. Nothing in the
SDK's helper APIs depends on the raw module boundary, so a future
component-model binding can sit under the same `World` trait.

## Scheduled CI coverage

Scheduled validation for `pkgs/id` (including the Rust Plaza guest SDK and
examples) is tracked in the
[Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) and runs
via [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml)
(`id`, daily at `08:41 UTC` via `41 8 * * *`, plus `workflow_dispatch`, with
`5`–`60` minute per-job timeouts).
