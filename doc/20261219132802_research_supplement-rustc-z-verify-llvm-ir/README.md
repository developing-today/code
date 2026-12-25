# Research Supplement: rustc `-Z verify-llvm-ir` Compiler Flag

- **Batch**: `21513-b396` (Track I, cells `I523-I525`)
- **Primary Sources**:
  - The Rust Unstable Book -- `verify_llvm_ir`: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/verify-llvm-ir.html>
  - Rust Compiler Development Guide -- Debugging LLVM: <https://rustc-dev-guide.rust-lang.org/backend/debugging.html>
  - Rust Issue #95874 (interaction with `-C no-prepopulate-passes` under the new LLVM Pass Manager): <https://github.com/rust-lang/rust/issues/95874>

## 1. Purpose and Default Behavior

`-Z verify-llvm-ir` is an internal unstable `rustc` flag (default: `no`, with no stabilization tracking issue) that runs LLVM's IR verifier to check generated LLVM IR for structural and semantic correctness during codegen.

## 2. LLVM Backend Debugging Workflow

In `rustc` backend debugging workflows, `-Z verify-llvm-ir` pairs with companion inspection and isolation flags:

- **`--emit=llvm-ir`** and **`-C save-temps`**: Dump textual `.ll` or intermediate `.bc` bitcode artifacts for standalone reproduction in `opt` or `llc`.
- **`-C no-prepopulate-passes`**: Inspect unoptimized LLVM IR emitted directly by `rustc` before LLVM's optimization pipeline runs (historically, `rust-lang/rust#95874` fixed a bug in `LLVMRustOptimizeWithNewPassManager` where `-Z verify-llvm-ir=yes` was skipped when `-C no-prepopulate-passes` was also passed).
- **`-Z print-llvm-passes`** and **`-C llvm-args=-opt-bisect-limit=<index>`**: Identify and bisect specific LLVM optimization passes when IR verification fails mid-pipeline.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust documentation and issue URLs resolve.
