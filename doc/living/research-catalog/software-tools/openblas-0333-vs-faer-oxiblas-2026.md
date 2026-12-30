---
slug: openblas-0333-vs-faer-oxiblas-2026
title: "OpenBLAS 0.3.29–0.3.33 vs. Pure-Rust Linear Algebra (faer & OxiBLAS) in 2026"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - oxiblas-faer-pure-rust-blas.md
  - rust-zig-roc-stable-abi-dll-boundaries.md
  - ../crosscutting/latency-ladder.md
---

# OpenBLAS 0.3.29–0.3.33 vs. Pure-Rust Linear Algebra (faer & OxiBLAS) in 2026

## Summary

**OpenBLAS** (`0.3.29` through `0.3.33` in 2025–2026) remains the workhorse open-source C/Assembly BLAS+LAPACK library across Linux, Windows, macOS, ARM64 SVE, and now dedicated **WebAssembly (`WASM128_GENERIC`)**, adding `bfloat16` (`BGEMM`/`BGEMV`), `FP16` (`SH`), batched GEMM extensions, and multithreaded LAPACK eigensolvers. At the same time, **pure-Rust linear algebra engines**—notably **`faer`** (`0.23+`) and **`OxiBLAS`** (`0.1`)—now match or exceed OpenBLAS on Apple Silicon and come within ~5% on `x86_64`, eliminating C/Fortran build chains, OpenMP thread-pool contention, and DLL symbol-collision headaches.

## Architecture & Evolution

- **OpenBLAS `0.3.29`–`0.3.33` Highlights**:
  - **WebAssembly Target**: Promoted preliminary Wasm support to a dedicated `WASM` architecture and `WASM128_GENERIC` target.
  - **Low-Precision & Batched Extensions**: Added `bfloat16` (`BGEMM`, `BGEMV`), `FP16` infrastructure (`SH` prefix), and `?GEMM_BATCH` / `?GEMM_BATCH_STRIDED` BLAS+CBLAS interfaces.
  - **ARM64 SVE / SME & `DYNAMIC_ARCH`**: Added optimized SVE `SAXPY`/`DAXPY`, `GEMV`, `BGEMM`/`BGEMV`, and multithreaded `SGEMM` kernels for `A64FX` and `NEOVERSEV1`/`V2`, fixed `ARMV9SME` single-threaded GEMM builds, and fixed `DYNAMIC_ARCH` CPU-parameter mismatches (e.g., Ubuntu's `0.3.32` `DYNAMIC_ARCH` OpenMP build selecting `Cooperlake` kernels on AMD Zen 5 in Eigen's Oct 2026 benchmarks).
  - **LAPACK & Concurrency Fixes**: Multithreaded `SLAED3`/`DLAED3` (accelerating `SSYEVD`/`DSYEVD` symmetric eigensolvers), reverted a `0.3.30` GEMM matrix-partitioning optimization that caused race conditions/invalid results, fixed non-serialized concurrent calls to parallelized `SYRK`, fixed an internal `CDOT`/`ZDOT` ABI mismatch, and renamed static-link `DllMain` on Windows to `OpenBLASDllMain` to prevent symbol collisions.
- **Pure-Rust Alternatives (`faer` & `OxiBLAS`)**:
  - **`faer` (`0.23+`)**: Pure-Rust dense and sparse linear algebra targeting medium-to-large matrices, with generalized/matrix-free eigenvalue & SVD solvers, sparse LDL, and optional Apple AMX acceleration.
  - **`OxiBLAS` (`0.1`)**: Pure-Rust BLAS engine using a 4x6 ARM64 NEON register-tiled microkernel, manual loop unrolling + `PRFM` prefetching, `beta=0` fast paths, Gauss 3M complex GEMM, and 2D blocked parallelism (`IC x JC`) to avoid thread contention.

## Design Trade-Offs & Failure Modes

- **Thread-Pool Oversubscription (OpenBLAS + Tokio/Rayon)**: Linking OpenBLAS (OpenMP or pthreads) inside a Rust service that already runs Rayon or Tokio workers frequently causes severe CPU oversubscription and tail-latency spikes unless `OPENBLAS_NUM_THREADS=1` (or `OMP_NUM_THREADS=1`) is enforced—and concurrent callers hitting OpenBLAS parallel routines historically surfaced subtle serialization bugs (such as the `SYRK` fix in `0.3.33`).
- **Build & Packaging Friction**: OpenBLAS requires C/Fortran toolchains, platform-specific assembly tuning, and careful `DYNAMIC_ARCH` vs. native flags (`-march=native` in Nix), plus Windows static-linking pitfalls (`OpenBLASDllMain`). Pure-Rust crates (`faer`, `oxiblas`) compile hermetically via `cargo` across Linux, macOS, Windows, Android, and Wasm with zero system libraries.
- **Small-Matrix vs. Large-Matrix Regimes**: `faer` is optimized for medium/large matrices (`>20` elements), whereas `nalgebra` or fixed-size SIMD math (`glam`) remains faster for tiny 3x3/4x4 game/graphics transforms.

## Benchmarks & Performance Signals

- **Eigen AMD Zen 5 Benchmark Suite (Oct 2026)**: Benchmarked OpenBLAS `0.3.32` (`DYNAMIC_ARCH`, OpenMP, `Cooperlake` kernel) alongside Intel oneMKL `2025.3` and Eigen on Zen 5 AVX-512/AVX2 and Apple M4 SME.
- **Pure-Rust vs. OpenBLAS Community Measurements (Sep–Dec 2025)**:
  - **`faer` 0.23** (user-reported M1 & x86 benchmarks): ~21% faster than OpenBLAS on Apple M1 (and within ~23% of Apple Accelerate when experimental AMX is enabled), and ~5% slower than OpenBLAS on x86.
  - **`OxiBLAS` 0.1** (author-reported Apple M3 benchmarks): Single-core `f64` GEMM reached `~43 Gflop/s` (100%–118% of OpenBLAS's `~27–36 Gflop/s`), `88.95 Gflop/s` single-thread `CGEMM` via 3M method, and `130.8 Gflop/s` (`f64`) / `324.3 Gflop/s` (`f32`) parallel throughput on M3.

## Cross-Platform, Wasm & Android Implications

- **Wasm & Android**: While OpenBLAS `0.3.33` adds `WASM128_GENERIC`, pure-Rust `faer` / `oxiblas` avoid Emscripten/Fortran cross-compilation altogether and integrate cleanly into `wasm32-unknown-unknown` and Android NDK (`aarch64-linux-android`) builds.

## Concrete Relevance to `developing-today/code`

- **Rust Services (`fleet`, `super`, `atlas`)**: Default to pure-Rust **`faer`** for medium/large linear algebra or embedding similarity math in Rust binaries to avoid C/Fortran Nix packaging and Rayon-vs-OpenMP thread-pool contention; reach for **OpenBLAS `0.3.33`** (with `OPENBLAS_NUM_THREADS=1` inside parallel workers) only when calling legacy C/Python/LAPACK ecosystems or needing `BGEMM`/`FP16` hardware kernels not yet in `faer`.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: OpenBLAS `0.3.29`–`0.3.33` changelog items (`WASM128_GENERIC`, `BGEMM`/`BGEMV`, `GEMM_BATCH_STRIDED`, `SLAED3`/`DLAED3`, `0.3.30` race revert, `SYRK` fix, `OpenBLASDllMain`) and Eigen's Oct 2026 Zen 5 benchmark setup are from official GitHub/GitLab sources.
- **Author/Community Claims**: `OxiBLAS` 118% Apple M3 GEMM numbers and `faer` +21% M1 / -5% x86 figures are author/community benchmarks rather than standardized independent suites.

## Primary Citations

- [OpenBLAS Official GitHub Releases (0.3.27–0.3.33)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [Eigen vs. BLAS/LAPACK Benchmarks on AMD Zen 5 & Apple M4 (Oct 2026)](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)
- [OxiBLAS Pure-Rust Apple Silicon Optimization Writeup](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)
- [faer 0.23 Release & Benchmark Discussion](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)
