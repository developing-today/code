---
slug: oxiblas-faer-pure-rust-blas
title: "Pure-Rust BLAS & LAPACK (faer & OxiBLAS): Microkernel Design vs. OpenBLAS and Accelerate"
category: software-tools
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0333-vs-faer-oxiblas-2026.md
---

# Pure-Rust BLAS & LAPACK (`faer` & `OxiBLAS`): Microkernel Design vs. OpenBLAS and Accelerate

## Starter Summary

Pure-Rust linear algebra crates **`faer`** (`0.23+`) and **`OxiBLAS`** (`0.1`) demonstrate that register-tiled SIMD microkernels (e.g., 4x6 ARM64 NEON with `PRFM` prefetching and 2D blocked parallelism) can match or surpass [OpenBLAS 0.3.33](openblas-0333-vs-faer-oxiblas-2026.md) on Apple Silicon while eliminating C/Fortran toolchains and Rayon-vs-OpenMP thread-pool contention.

## Key Questions for `r2` Promotion

1. **x86_64 AVX-512 / Zen 5 Parity**: How do `faer` and `OxiBLAS` perform on AMD Zen 5 AVX-512 and Intel Sapphire/Emerald Rapids compared to Eigen's Oct 2026 OpenBLAS `0.3.32` and oneMKL `2025.3` baselines?
2. **Wasm SIMD128 & Android ARM64**: What are the binary size and throughput numbers for `faer` vs. OpenBLAS `WASM128_GENERIC` on `wasm32` and Android `arm64-v8a`?
3. **LAPACK Decomposition Coverage**: Which dense/sparse factorizations (LU, QR, Cholesky, SVD, generalized eigensolvers) in `faer` are production-ready vs. still maturing in `OxiBLAS`?

## Primary Citations

- [OxiBLAS Apple Silicon Optimization Writeup](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)
- [faer 0.23 Release Notes & Discussion](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)
