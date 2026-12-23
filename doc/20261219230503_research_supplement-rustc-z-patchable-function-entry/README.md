# Research Supplement: `rustc -Z patchable-function-entry` Compiler Flag (I550-I552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track I (`I550-I552`)
- **Primary Sources**:
  - [patchable_function_entry - The Rust Unstable Book](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/patchable-function-entry.html)
  - [LLVM Language Reference Manual (`patchable-function-entry`)](https://llvm.org/docs/LangRef.html)

## Overview

The nightly `rustc` flag `-Z patchable-function-entry` emits target-specific NOP padding around function entry labels by lowering to LLVM's `"patchable-function-entry"` function attribute. This enables zero-recompilation live patching, runtime instrumentation, and low-overhead kernel/user-space tracing (such as Linux `ftrace` and livepatch) that overwrite the NOP sled at runtime with a trampoline jump.

## Syntax and Codegen Parameters

1. **Parameter Forms**:
   - `-Z patchable-function-entry=total_nops`
   - `-Z patchable-function-entry=total_nops,prefix_nops`
   - `-Z patchable-function-entry=total_nops,prefix_nops,record_section`
2. **Prologue Layout**:
   - Emits `total_nops` target-specific NOP instructions in total, with `prefix_nops` placed immediately before the function entry label and the remainder immediately after the entry label.
   - Optional `record_section` controls recording patchable entry locations into a dedicated object section so runtime loaders or tracers can discover patch sites without symbol-table scans.

## Relevance to `developing-today/code`

- **Low-Overhead Runtime Observability**: Patchable function prologues demonstrate how systems binaries can pay near-zero steady-state overhead (a handful of NOPs) while preserving the ability to attach dynamic probes or hotfixes in production.
- **Codegen Footprint Trade-Offs**: Adding NOP sleds across every function increases instruction-cache footprint, so selective per-crate or profile-scoped application is preferable to global enablement.

## References

- The Rust Unstable Book, "patchable-function-entry": https://doc.rust-lang.org/beta/unstable-book/compiler-flags/patchable-function-entry.html
- LLVM Language Reference Manual: https://llvm.org/docs/LangRef.html
