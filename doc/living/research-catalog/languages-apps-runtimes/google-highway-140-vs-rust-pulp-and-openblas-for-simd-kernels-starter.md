# Google Highway `1.4.0` (`vqsort` / `wasm128`) vs. Rust `pulp` & OpenBLAS for SIMD Kernels

- **Slug**: `google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (promoted from `r1` starter draft — primary-source grounded SIMD dispatch, FFI trade-offs, and cross-platform guidance)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [Google Highway (`1.4.0`, 2026): Performance-Portable Length-Agnostic SIMD, Runtime Dispatch & `wasm128`](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
  - [OpenBLAS `0.3.30`–`0.3.33` (`wasm128`, Apple M4 SME, `bfloat16`/`fp16`, Dynamic Arch & Fork GEMM Fixes)](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Choosing between **Google Highway `1.4.0`** (C++ VLA SIMD + runtime dispatch), **pure-Rust `pulp`/`faer`**, and **OpenBLAS `0.3.33`** comes down to three engineering boundaries: **FFI complexity**, **kernel workload class**, and **binary-size budget across x86-64, Android ARM64, and `wasm32`**. Highway `1.4.0` (dual-licensed Apache-2.0 OR BSD-3-Clause; rolled out in FreeBSD `2026Q4`, Alpine `1.4.0-r1`, and CRAN `1.4.0-1` on Dec 12, 2026) is the strongest portable SIMD toolkit when you already sit in C/C++ or need specialized `libhwy_contrib` primitives (`vqsort`, 1-ULP `Exp()`, 4-ULP `Log()`, and scalable SVE/RVV/POWER/s390x/LoongArch/`wasm128` coverage). For pure-Rust crates in `developing-today/code`, however, **`pulp` (and `faer` for dense linear algebra)** avoids `extern "C"` FFI friction, C++ toolchain dependencies in Nix/Wasm builds, and cross-language LTO barriers—while **OpenBLAS `0.3.33`** remains reserved strictly for heavy dense BLAS/LAPACK GEMM workloads where hand-tuned assembly microkernels dominate.

## Architecture, Dispatch & Workload Fit

### 1. Google Highway `1.4.0` (`HWY_DYNAMIC_DISPATCH` & `libhwy_contrib`)

- **Vector-Length-Agnostic (VLA) Model**: Kernels express loops via `ScalableTag<T>` and `Lanes(d)` strides rather than fixed 128/256-bit widths, compiling cleanly across x86 (SSE4/AVX2/AVX-512), Arm (NEON/SVE), RISC-V (RVV), POWER, s390x, LoongArch, and WebAssembly (`wasm128`). Notably, Go's September 2026 platform-independent SIMD proposal explicitly modeled its interface on Highway's VLA design.
- **Multi-Target Runtime Dispatch**: Including `foreach_target.h` compiles each kernel header once per enabled ISA namespace and builds a runtime dispatch table resolved via CPUID/auxval (`supported_targets()`, `dispatched_target()`), eliminating `-march=native` portability crashes (`SIGILL`).
- **`libhwy_contrib` Advantage**: Ships production-hardened **`vqsort`** (vectorized quicksort), transcendental math (`Exp()` accurate to 1 ULP, `Log()` accurate to 4 ULP), `unroller-inl.h`, and dot-product primitives that would take months to replicate safely by hand.

### 2. Pure-Rust `pulp` & `faer`

- **Zero-FFI Safe Runtime Dispatch**: `pulp` uses `Arch::new()` to detect host CPU features (`is_x86_feature_detected!` / ARM feature checks) and dispatches generic Rust closures annotated with `#[inline(always)]` into target-specific monomorphizations (`#[target_feature(enable = "...")]`), keeping the entire hot path visible to LLVM/rustc inlining and Cargo/Nix cross-compilation.
- **Dense Linear Algebra (`faer`)**: Built directly on `pulp`, `faer` delivers pure-Rust GEMM/LU/QR/SVD without C/Fortran ABI shims or OpenBLAS's global thread-pool/fork hazards.

### 3. OpenBLAS `0.3.33` (`DYNAMIC_ARCH`)

- **Scope**: Specialized hand-assembled dense BLAS/LAPACK kernels (`SGEMM`/`DGEMM`, `bfloat16`/`fp16`, Apple M4 SME, `wasm128` generic fallback). Not a general-purpose SIMD toolkit for sorting, hashing, or custom DSP.

## Comparative Matrix: Highway `1.4.0` vs. Rust `pulp`/`faer` vs. OpenBLAS `0.3.33`

| Dimension                    | Google Highway (`1.4.0`, C++)                                                                       | Rust `pulp` / `faer` (Pure Rust)                                                                 | OpenBLAS (`0.3.33`, C/ASM)                                                   |
| :--------------------------- | :-------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| Primary Sweet Spot           | Custom C++ DSP/codecs, `vqsort`, 1–4 ULP `Exp`/`Log`, broad exotic ISAs (RVV/SVE/POWER)             | Pure-Rust vector distance, custom kernels, dense linear algebra (`faer`) in Cargo/Nix workspaces | Large dense BLAS/LAPACK GEMM/solvers when C/Fortran ABI is already present   |
| FFI & Build Friction in Rust | Requires `extern "C"` wrapper + C++17 compiler (`cc`/`cmake`) + cross-target sysroots               | Zero FFI; pure `cargo build` across Linux, Android NDK, and `wasm32-unknown-unknown`             | Heavy C/Fortran build + `DYNAMIC_ARCH` binary footprint + thread-pool config |
| `.text` Size & Compile Time  | `foreach_target.h` multiplies compile time and `.text` per enabled ISA unless target mask is pruned | Moderate monomorphization overhead (x86 AVX2/AVX-512 + NEON); zero C++ header bloat              | Large `DYNAMIC_ARCH` shared/static library                                   |
| `wasm32` (`simd128`) Path    | Native `wasm128` backend via Emscripten/Clang C++ toolchain                                         | Native Rust `-C target-feature=+simd128` (`core::arch::wasm32`) with zero C++ glue               | Generic `wasm128` fallback; oversized for browser bundles                    |
| Determinism / Bit Identity   | SIMD reductions & `Exp` (1 ULP) / `Log` (4 ULP) can differ in last bits vs scalar `libm`            | Same IEEE-754 reassociation caveat across SIMD widths                                            | Same + thread-scheduling non-determinism in parallel GEMM                    |

## Failure Modes & Practical Decision Rules

1. **FFI Call-Overhead Trap**: Wrapping tiny per-vector kernels (e.g., 128-dim cosine similarity on a single vector) across an `extern "C"` boundary into Highway loses cross-language inlining and can negate SIMD speedups unless calls are batched over contiguous slices.
2. **Unpruned `HWY_DYNAMIC_DISPATCH` `.text` Bloat**: Compiling every Highway target (SSE2, SSSE3, SSE4, AVX2, AVX-512, AVX-512 Zen4, AVX10) balloons `.text` and Nix build times. Always restrict `HWY_DISABLED_TARGETS` to the real deployment fleet (e.g., SSE4 + AVX2 + AVX-512 on x86-64; NEON + SVE2 on ARM64).
3. **Lockstep / Rollback Determinism Prohibition**: Neither Highway's `Exp`/`Log` (`1–4 ULP`) nor variable-width SIMD horizontal reductions are bit-identical across x86 AVX2, ARM64 NEON, and `wasm128`. Keep SIMD out of bit-exact `GGRS` / ROC Arcade simulation ticks; restrict it to rendering, audio DSP, embeddings, and indexing.
4. **When Highway Justifies C++ FFI**: Use Highway `1.4.0` from Rust **only** when a hot, batched workload is dominated by **`vqsort`** (e.g., sorting millions of keys/postings) or **vectorized transcendental math (`Exp`/`Log`)** where pure-Rust `pulp` lacks an equivalent vetted kernel.

## Verified Facts vs Vendor Claims vs Speculation

- **Verified Facts**:
  - Google Highway `1.4.0` is dual-licensed Apache-2.0 OR BSD-3-Clause, packaged in FreeBSD `2026Q4`, Alpine Linux `1.4.0-r1`, and CRAN `highway 1.4.0-1` (Dec 12, 2026).
  - Highway `1.4.0` provides `HWY_DYNAMIC_DISPATCH` via `foreach_target.h`, `vqsort`, `Exp()` accurate to 1 ULP, `Log()` accurate to 4 ULP, and backends spanning x86, Arm, POWER, s390x, RISC-V, LoongArch, and `wasm128`.
  - Go's September 2026 platform-independent SIMD proposal explicitly modeled its length-agnostic design on Highway.
- **Vendor / Ecosystem Claims**:
  - Highway and `pulp`/`faer` documentation both emphasize near-hand-tuned assembly throughput via runtime dispatch without `-march=native` portability loss.
- **Speculation & Open Local Benchmarks**:
  - Exact `.text` byte delta of pruned `HWY_DYNAMIC_DISPATCH` vs `pulp` in Nix release builds and exact browser `wasm128` vs Rust `-C target-feature=+simd128` timings on `developing-today/code` DSP/vector-distance kernels remain to be measured in a local benchmark harness.

## Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id` & `Super`**: Default to pure-Rust **`pulp`/`faer`** for vector search, indexing, and audio/media DSP so `id` keeps zero-C++ cross-compilation across Linux, Android, and `wasm32`.
- **`Roc` & ROC Arcade**: Keep `wasm32` SIMD (`-C target-feature=+simd128`) strictly in non-simulation audio/renderer paths so lockstep rollback stays bit-exact.
- **`Launchpad` & `Fleet`**: Only introduce a C++ Highway `1.4.0` static library (`HWY_DISABLED_TARGETS` pruned) if `Fleet` or `Launchpad` indexing/analytics bottlenecks prove dominated by `vqsort` or batch transcendental math in `samply`/`perf` profiles.

## Primary Citations

- [GitHub — `google/highway` (`1.4.0`)](https://github.com/google/highway)
- [CRAN `highway 1.4.0-1` Reference Manual (Dec 12, 2026)](https://cran.rstudio.com/web/packages/highway/refman/highway.html)
- [Highway CRAN Changelog (Dec 12, 2026)](https://highway.louisaslett.com/news/index.html)
- [FreshPorts — `devel/highway 1.4.0` (`2026Q4`)](https://www.freshports.org/devel/highway/?branch=2026Q4)
- [Phoronix — Go's Improving SIMD Support Modeled Around Google Highway (Sep 25, 2026)](https://www.phoronix.com/news/Go-SIMD-2026)
- [Companion Catalog Article — Google Highway `1.4.0` Deep Dive](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
