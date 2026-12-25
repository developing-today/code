# `rustc -Z sanitizer-cfi-minimal-runtime` Unstable Compiler Flag

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track I (`I814-I816`)
- Batch: `21513-b617` (`code-producer-seat`)

## Overview

In nightly `rustc`, `-Z sanitizer-cfi-minimal-runtime` (documented in The Rust Unstable Book under `compiler-flags/sanitizer-cfi-minimal-runtime.html`) enables the **minimal UndefinedBehaviorSanitizer (UBSan) runtime** for Control Flow Integrity (CFI) checks (default: `no`). It is an internal/unstable compiler option (no public tracking issue) designed for hardened production builds where full UBSan diagnostic formatting and symbolization overhead is undesirable.

## Mechanism & Compiler Enforcement

1. **Minimal Runtime vs. Full UBSan Runtime**:
   - Standard `-Z sanitizer=cfi` builds either trap directly on indirect-call type mismatches or link against the full UBSan diagnostic runtime when recovery/reporting is enabled.
   - Enabling `-Z sanitizer-cfi-minimal-runtime` instructs LLVM codegen to target Clang/LLVM's minimal UBSan runtime (`-fsanitize-minimal-runtime`), drastically shrinking runtime footprint, avoiding heavy diagnostic dependencies, and emitting compact error reporting suitable for production or resource-constrained targets.
2. **Target-Modifier Consistency Check**:
   - In `rustc_session::config::target_modifier_consistency_check::sanitizer_cfi_minimal_runtime`, `rustc` treats `-Z sanitizer-cfi-minimal-runtime` as a target modifier that must remain consistent across crates linked into the same CFI-protected artifact so mismatched runtime expectations do not slip across crate boundaries.
3. **Mixed Rust/C/C++ Binary Alignment**:
   - When building cross-language CFI binaries ("mixed binaries" combining Rust and C/C++ via LTO), `-Z sanitizer-cfi-minimal-runtime` in `rustc` pairs with Clang's `-fsanitize-minimal-runtime` flag so both Rust and C/C++ translation units link against the same minimal UBSan runtime library.

## Engineering Guidance

- Pass `-Z sanitizer-cfi-minimal-runtime` consistently via `RUSTFLAGS` (including `-Z build-std` when rebuilding `core`/`std`) to satisfy target-modifier consistency checks across the full crate graph.
- Treat this flag as nightly-only and compiler-internal; pin nightly toolchains in CI when validating hardened CFI builds.

## Primary Sources

- The Rust Unstable Book -- `sanitizer_cfi_minimal_runtime`: https://doc.rust-lang.org/nightly/unstable-book/compiler-flags/sanitizer-cfi-minimal-runtime.html
- `rustc_session::config::target_modifier_consistency_check::sanitizer_cfi_minimal_runtime`: https://doc.rust-lang.org/beta/nightly-rustc/rustc_session/config/target_modifier_consistency_check/fn.sanitizer_cfi_minimal_runtime.html
- Clang UndefinedBehaviorSanitizer Documentation (`-fsanitize-minimal-runtime`): https://clang.llvm.org/docs/UndefinedBehaviorSanitizer.html
