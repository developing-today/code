---
slug: rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026
title: "Rust Compiler Performance & Backends (2025–2026): 64-Byte Cache-Line AST Nodes, 28% Faster rustdoc, rustc_codegen_gcc Cross-Language LTO & Cranelift"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - rustc-codegen-cranelift-and-cache-line-profiling-for-developing-today-ci.md
  - rust-completion-io-2026-compio-monoio-tokio-uring-thread-per-core-iggy-tail-latency-and-http-arena-tradeoffs-2026.md
---

# Rust Compiler Performance & Backends (2025–2026): `64`-Byte Cache-Line AST Nodes, `28%` Faster `rustdoc`, `rustc_codegen_gcc` Cross-Language LTO & `Cranelift`

## Summary

Rust compilation speed and backend diversity advanced on two fronts in 2025–2026: inside upstream **`rustc`**, Nicholas Nethercote's **July 31, 2026** performance report documents a **`28%` `rustdoc` wall-time drop**, `2.90%` mean non-rustdoc wall-time speedup, **`64`-byte cache-line-aligned AST expression nodes** (cutting cache misses up to `29%`), and a `40%` worst-crate speedup from shrinking a struct below LLVM's `128`-byte `memcpy` threshold; meanwhile, alternative backends **`rustc_codegen_gcc`** (cross-language Rust+C LTO done, `60%` Rust CI tests passing) and **`rustc_codegen_cranelift`** mature fast debug codegen and non-LLVM target reach.

## Architecture & Engineering Findings

- **Upstream `rustc` Micro-Architecture (Jul 31, 2026)**:
  - **Cache-Line Struct Discipline (`#158720`)**: Shrinking AST expression nodes from `72` bytes to **`64` bytes** (down from `104` bytes years earlier) fit each node into a single CPU cache line and cut cache miss rates up to **`29%`**.
  - **LLVM `128`-Byte `memcpy` Cliff**: LLVM emits `memcpy` calls for value moves `> 128` bytes; shrinking a hot type to **`104` bytes** and eliminating two-thirds of moves reduced wall-time by **`40%`** on the two worst crates.
  - **Incremental & Doc Tooling**: Dep-graph read deduplication (`#158794`, `#159115`) cut instruction counts up to `10%`, HIR query merging (`#155678`) saved up to `3%`, and `rustc-perf` now benchmarks `rustdoc-json` (`#2515`) used by `cargo-semver-checks`.
- **Alternative Codegen Backends**:
  - **`rustc_codegen_gcc`** (`blog.antoyo.xyz`, Progress Report #38): Loads into standard `rustc` (distinct from the `gccrs` frontend), enabling GCC optimizations and non-LLVM architectures. **Cross-language LTO** (inlining C object functions into Rust) is complete, Rust CI test pass rate rose from `30%` to **`60%`**, and SIMD target-feature detection stands at **`82%`**. Remaining gaps: debug info, unwinding fixes, extra architectures, and `rustup` distribution.
  - **`rustc_codegen_cranelift`**: Maintained by `bjorn3` for rapid debug builds where LLVM's optimization pipeline dominates edit-compile-test latency.

## Design Trade-Offs & Failure Modes

- **Backend Parity Gaps**: Neither `rustc_codegen_cranelift` nor `rustc_codegen_gcc` yet matches LLVM across full DWARF debug info, unwinding edge cases, and all SIMD intrinsics—use `Cranelift` strictly for local debug iteration while shipping release/Nix builds with LLVM.
- **Hidden Struct-Size Regressions**: Adding a single field that pushes a hot enum/struct past `64` bytes (cache line) or `128` bytes (LLVM `memcpy` cliff) silently degrades hot-loop throughput across both compilers and application code (`id`, `Fleet`, `ROC Arcade`).

## Concrete Relevance to `developing-today/code`

- **Workspace Compile Speed & Struct Audits**: Apply **[`rustc_codegen_cranelift` dev profiles and static `size_of::<T>()` assertions (`<= 64B` / `<= 128B`) in `developing-today/code`](rustc-codegen-cranelift-and-cache-line-profiling-for-developing-today-ci.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `2.90%` mean non-rustdoc wall-time speedup, `28%` `rustdoc` reduction, `rustdoc-json` `rustc-perf` addition (`#2515`), AST expression node shrink `72B -> 64B` (`#158720`, up to `29%` fewer cache misses), `128B` LLVM `memcpy` threshold -> `104B` (`40%` worst-crate wall-time drop), dep-graph deduplication (`#158794`/`#159115`), `rustc_codegen_gcc` cross-language LTO completion / `60%` CI tests / `82%` target features, and `rustc_codegen_cranelift` maintenance status are verified directly from `nnethercote.github.io`, `blog.antoyo.xyz`, and `r/rust`.

## Primary Citations

- [Nicholas Nethercote — How to Speed Up the Rust Compiler in July 2026 (Jul 31, 2026)](https://nnethercote.github.io/2026/07/31/how-to-speed-up-the-rust-compiler-in-july-2026.html)
- [Antoyo's Blog — `rustc_codegen_gcc` Progress Report #38 (Cross-Language LTO, `60%` CI, Oct 12, 2025)](https://blog.antoyo.xyz/rustc_codegen_gcc-progress-report-38)
- [Reddit `r/rust` — `rustc_codegen_cranelift` Progress Report (Jul 2025)](https://www.reddit.com/r/rust/comments/1lqet2y/progress_report_on_rustc_codegen_cranelift_june/)
