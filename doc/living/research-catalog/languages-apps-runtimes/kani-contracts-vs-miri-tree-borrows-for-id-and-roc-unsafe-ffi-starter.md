# Starter Draft: Kani Contracts & Stubs vs. Miri Tree Borrows for `id` and `Roc` `unsafe`/FFI Crates

- **Slug**: `kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md`](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Design a two-layer Rust verification gate in `developing-today/code` pairing **Kani** (`#[kani::loop_invariant]`, `#[kani::stub_verified]`) for exhaustive symbolic bounds/overflow/panic proofs on `id` wire codecs and `Roc` fixed-point math with **Miri Tree Borrows** for aliasing and provenance checks.

## Open Questions for `r2` Promotion

1. Which crates in `developing-today/code` compile cleanly under Kani's pinned nightly toolchain without workspace MSRV conflicts?
2. How fast do 5–10 starter Kani proof harnesses run on `id` frame parsing and `Roc` slice-marshaling helpers in CI?
3. Can we share Nix derivation caching for `cargo-kani` + CBMC across Linux CI runners?
