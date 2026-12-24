# Starter Draft: `Miri` (`-Zmiri-tree-borrows`) & `BorrowSanitizer` CI Gate for Rust/Zig FFI

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
  - [../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)

## Goal

Establish a reproducible CI UB-detection gate in `developing-today/code` running `cargo +nightly miri test -Zmiri-tree-borrows -Zmiri-strict-provenance` on `unsafe`/FFI marshaling crates and tracking `BorrowSanitizer` (`BSan`) for cross-language Rust/C/Zig checks.

## Open Questions for `r2`

1. Which workspace crates contain `unsafe` blocks or C-ABI structs that can run under Miri today without OS-syscall mocks?
2. What is the CI wall-clock cost of adding a nightly Miri job on a filtered subset of crates?
3. How should `MaybeUninit` out-parameters at Rust<->Zig/Roc boundaries be wrapped to guarantee Tree Borrows + strict provenance compliance?
