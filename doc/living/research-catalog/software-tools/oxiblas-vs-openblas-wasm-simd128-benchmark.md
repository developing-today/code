---
slug: oxiblas-vs-openblas-wasm-simd128-benchmark
title: "Benchmarking OxiBLAS (wasm32 SIMD128 + AVX2/NEON) vs. OpenBLAS for Pure-Rust Numerics"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0334-vs-oxiblas-pure-rust-simd-sve-sme2-2026.md
---

# Benchmarking `OxiBLAS` (`wasm32` `SIMD128` + `AVX2`/`NEON`) vs. `OpenBLAS` for Pure-Rust Numerics

## Starter Summary

Evaluates [`OxiBLAS` (pure Rust BLAS/LAPACK) vs. `OpenBLAS 0.3.34`](openblas-0334-vs-oxiblas-pure-rust-simd-sve-sme2-2026.md) for cross-platform `x86_64`, `aarch64`, and browser `wasm32` `SIMD128` matrix/vector workloads.

## Key Questions for `r2` Promotion

1. **GEMM Throughput Parity**: Compare `OxiBLAS` vs. `OpenBLAS 0.3.34` on small (`64x64`) and medium (`1024x1024`) `f32`/`f64` GEMM.
2. **Symbol Isolation**: Confirm safe Cargo feature gating so `OxiBLAS`'s `#[no_mangle]` `cblas_*` symbols never collide with system `OpenBLAS`.

## Primary Citations

- [GitHub — `cool-japan/oxiblas`](https://github.com/cool-japan/oxiblas)
