# `rustc` LLVM Inspection Flags: `-C save-temps`, `-C remark`, and `-C llvm-args`

- **Track / Cells**: Track I (`I406`, `I407`, `I408`)
- **Batch**: `21513-b308`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/rustc/codegen-options/index.html
  - https://rustc-dev-guide.rust-lang.org/backend/debugging.html

## Overview

When investigating performance regressions, missed vectorization/inlining, or LLVM backend crashes, `rustc` exposes codegen (`-C`) flags that preserve intermediate bitcode artifacts, emit optimization remarks, and forward options directly into the LLVM backend.

## `-C save-temps`

- **Behavior**: Preserves temporary compilation outputs (`.bc` LLVM bitcode snapshots at successive pipeline stages, object files, and intermediate artifacts) in the compiler output directory (`--out-dir`) instead of deleting them at the end of compilation.
- **Workflow for LLVM bug minimization**:
  - Combine with `-C codegen-units=1` (and optionally `-C debuginfo=0` to declutter IR) so LLVM runs on a single deterministic unit.
  - Feed the saved `.bc` files directly into `llc` to isolate backend failures from the Rust frontend, or disassemble them into human-readable `.ll` text via `llvm-dis`.

## `-C remark=<passes>`

- **Behavior**: Instructs LLVM to print optimization remarks for a space-separated list of optimization passes (or `-C remark=all` to emit remarks for every pass).
- **Use Cases**: Verifying whether hot loops were auto-vectorized (`loop-vectorize`), whether functions were inlined (`inline`), or why specific transformations were skipped.

## `-C llvm-args=<args>` and `-C no-prepopulate-passes`

- **`-C llvm-args=<args>`**: Forwards space-separated flags directly to LLVM (matching options accepted by `llc` and `opt`):
  - `-C llvm-args=-print-before-all` to dump IR before every LLVM pass (note: `-print-*` prints only the current IR unit without full module declarations, so use `-C save-temps` or `--emit=llvm-ir` for standalone reproducers).
  - `-C llvm-args=-opt-bisect-limit=<index>` to binary-search which exact LLVM optimization pass introduced a miscompilation.
- **`-C no-prepopulate-passes`**: Prevents `rustc` from populating the default LLVM optimization pass pipeline, allowing inspection of the raw unoptimized LLVM IR emitted directly by `rustc_codegen_llvm`.
- **`-C passes=<list>`**: Supplies a space-separated list of additional LLVM passes to run.

## Practical Debugging Recipe

```bash
RUSTFLAGS="-C codegen-units=1 -C debuginfo=0 -C save-temps -C remark=inline" cargo build --release
```
