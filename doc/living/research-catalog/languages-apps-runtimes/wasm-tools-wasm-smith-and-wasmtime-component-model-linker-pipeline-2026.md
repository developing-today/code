# `wasm-tools`, `wasm-smith`, and Wasmtime Component Model Linker Pipeline (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane3-b044-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

While [Binaryen & `wasm-opt` (`version_125`–`version_134.a`)](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md) handles low-level core-module optimization, code splitting, and export pruning, production WebAssembly toolchains increasingly compose core modules into WIT-typed components using Bytecode Alliance's `wasm-tools` (`component new`, `compose`, `validate`, `strip`), `wasm-smith` differential fuzzing, and Wasmtime's component linker.

## Key Questions for `r2` Promotion

1. **Pass Ordering (`wasm-opt` vs. `wasm-tools component new`)**: Which Binaryen passes (`-Oz`, `RemoveExports`, `wasm-split`) are safe before componentization vs. which must run strictly on core modules prior to adapter wrapping?
2. **Wasm 3.0 & Post-3.0 Proposal Parity**: Compare proposal support matrices (Stack Switching, Wide Arithmetic, FP16 SIMD, GC) across `wasm-tools`, Binaryen `version_133`–`134.a`, and current Wasmtime releases.
3. **Differential Fuzzing**: How to combine `wasm-smith` with Binaryen's `version_130` Fuzz-against-JS mode (`#8655`) and `wasm-reduce` for Roc/Zig Wasm backend regression testing.
4. **ABI & Host Glue**: Evaluate WIT canonical ABI overhead vs. direct C-ABI / `dlopen` boundaries for `developing-today/code` plugins.

## Cross-Links

- **Parent `r2` Deep Dive**: [WebAssembly Binaryen & `wasm-opt` (`version_125`–`version_134.a`) (2026)](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)
- **Related Lane 3 Note**: [Roc Compiler Zig Rewrite (2025–2026)](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md)
