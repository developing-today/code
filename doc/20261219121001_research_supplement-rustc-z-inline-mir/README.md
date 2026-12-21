# Research Supplement: rustc -Z inline-mir Compiler Flags

- **Batch**: `21513-b394` (Track I, cells `I520-I522`)
- **Primary Sources**:
  - Rust Issue #123174 (`-Z inline-mir-hint-threshold` and MIR inlining interaction with UB checks): <https://github.com/rust-lang/rust/issues/123174>
  - Rust Issue #148076 (isolating compile-time hangs with `-Z inline-mir=no`): <https://github.com/rust-lang/rust/issues/148076>
  - Rust Issue #160964 (opt-level-dependent inline const behavior with `-Z inline-mir=no`): <https://github.com/rust-lang/rust/issues/160964>

## 1. Role in the MIR Optimization Pipeline

`-Z inline-mir` toggles `rustc`'s Mid-level Intermediate Representation (MIR) inlining pass, which runs prior to monomorphization and LLVM/Cranelift codegen. Unlike LLVM's backend inliner, MIR inlining operates on generic or partially instantiated Rust MIR, reducing downstream monomorphization volume and enabling earlier MIR simplifications.

## 2. Companion Tuning and Diagnostic Flags

- **`-Z inline-mir=yes|no`**: Explicitly enables or disables MIR inlining (useful for bisecting compile-time regressions, ICEs, or miscompilations between MIR optimization and backend codegen).
- **`-Z inline-mir-hint-threshold=<N>`**: Adjusts the cost threshold for functions annotated with `#[inline]`, helping diagnose edge cases where extra MIR statements (such as UB checks) push small helpers like `Vec::deref` just over the default inlining budget.
- **`-Z inline-mir-preserve-debug`**: Controls whether debuginfo is preserved across MIR inlining boundaries.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust issue URLs resolve.
