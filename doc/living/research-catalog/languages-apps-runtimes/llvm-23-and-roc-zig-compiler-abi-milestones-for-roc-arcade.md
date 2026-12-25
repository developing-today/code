# Starter Draft: LLVM 23 & Roc 0.1.0 ABI Milestones for ROC Arcade and Nix CI

- **Slug**: `llvm-23-and-roc-zig-compiler-abi-milestones-for-roc-arcade`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Roc 0.1.0 (Nov 30, 2026) and LLVM 23 / `lld 23` / `rustc` PGO-BOLT Performance Engineering](./llvm-22-to-23-clangir-bolt-and-roc-zig-compiler-late-2026.md)
- **Related Articles**:
  - [Roc Zig Compiler & Wasm Playground Tracking for ROC Arcade](./roc-zig-compiler-wasm-playground-tracking-for-roc-arcade.md)
  - [Cargo PGO & BOLT Release Pipeline with Gungraun Gates for `id` & Fleet](./cargo-pgo-and-bolt-release-pipeline-with-gungraun-gates-for-id-and-fleet-2026.md)

## Evaluation Scope

Plan the migration of `developing-today/code` Roc packages and ROC Arcade hosts onto the official **`Roc 0.1.0`** release (Nov 30, 2026) with PIE/PIC host compliance (`roc#12949`) and quantify **LLVM 23 / `lld 23`** + **PGO Clippy** speedups in Nix CI.

## Open Questions to Verify in Next Pass

1. **Roc `0.1.0` Host ABI Delta**: Diff our existing `roc-kit` and ROC Arcade host glue against `Roc 0.1.0` release binaries on Linux `x86_64` and macOS `arm64`.
2. **PIE/PIC Host Verification**: Confirm all native Rust/Zig ROC Arcade hosts link cleanly as PIE/PIC with ASLR enabled.
