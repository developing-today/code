# `rustc -Z metadata-crate-hash` Unstable Compiler Flag

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track I (`I811-I813`)
- Batch: `21513-b615` (`code-producer-seat`)

## Overview

In nightly `rustc`, `-Z metadata-crate-hash` (documented in The Rust Unstable Book under `compiler-flags/metadata-crate-hash.html` and parsed via `rustc_session::config::dbopts::metadata_crate_hash`) controls how the compiler computes a crate's **Strict Version Hash (SVH)**, the cryptographic fingerprint used to uniquely identify a compiled crate artifact and verify ABI/metadata compatibility across downstream crates.

## Mechanism & Flag Modes

1. **Metadata-Derived SVH (Default Path)**:
   - Computes the crate hash (SVH) directly from the encoded crate metadata payload rather than maintaining a separate parallel HIR/item-walking hash computation.
   - Aligns the SVH directly with the serialized metadata bytes consumed by downstream crates, ensuring that any metadata-visible change perturbs the crate hash while avoiding redundant hashing work.
2. **Legacy Fallback (`-Z metadata-crate-hash=no`)**:
   - Explicitly setting `-Z metadata-crate-hash=no` reverts `rustc` (as referenced in `rustc_middle::ty::context::TyCtxt`) to the legacy fallback path where `crate_hash` hashes individual crate items separately rather than hashing the encoded crate metadata.
   - Primarily useful for compiler regression bisecting, verifying determinism differences between metadata encoding and item hashing, or isolating SVH-mismatch diagnostics in nightly toolchains.

## Engineering & Build-System Implications

- **Downstream Crate Compatibility**: Because the SVH is embedded into `.rmeta`/`.rlib` artifacts and checked when linking dependencies, toggling `-Z metadata-crate-hash` mid-build invalidates cached downstream artifacts and can trigger crate-hash mismatch errors unless the full dependency graph is rebuilt with consistent flags.
- **Reproducible Builds**: Deriving the SVH from encoded metadata makes metadata determinism bugs immediately visible in the crate hash; teams tracking bit-for-bit reproducible Rust builds can compare SVHs across builds to verify whether non-determinism originates in metadata encoding versus codegen.
- **Nightly Stability Boundary**: As a `-Z` unstable compiler option, `-Z metadata-crate-hash` carries no stability guarantee and should be restricted to compiler diagnostics, bisect scripts, and nightly CI experiments.

## Primary Sources

- The Rust Unstable Book -- `metadata_crate_hash`: https://doc.rust-lang.org/unstable-book/compiler-flags/metadata-crate-hash.html
- `rustc_session::config::dbopts::metadata_crate_hash` API Docs: https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/config/dbopts/fn.metadata_crate_hash.html
- `rustc_middle::ty::context::TyCtxt` API Docs: https://doc.rust-lang.org/beta/nightly-rustc/rustc_middle/ty/context/struct.TyCtxt.html
