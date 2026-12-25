# `faer` (`faer-rs`) — Pure-Rust Dense & Sparse Linear Algebra

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `#20785` (Research Epic)
- **Related Entries:** [`openblas-faer-blas-lapack-simd-abi.md`](openblas-faer-blas-lapack-simd-abi.md), [`blis-flame-gemm-microkernel-framework.md`](blis-flame-gemm-microkernel-framework.md), [`android-ndk-elf-16kb-page-alignment.md`](../topics-concepts/android-ndk-elf-16kb-page-alignment.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-01-21`

## 1. Overview

**`faer`** (`sarah-quinones/faer-rs`) is a pure-Rust dense and sparse linear algebra library designed for portability, numerical correctness, and performance comparable to C/Fortran BLAS/LAPACK implementations without C/Fortran FFI, `libopenblas.so` packaging, or LP64/ILP64 ABI hazards ([faer-rs GitHub](https://github.com/sarah-quinones/faer-rs)).

## 2. Key Technical Highlights (Initial Extraction)

- **Runtime SIMD via `pulp`:** Uses the companion `pulp` crate to dispatch vectorized kernels at runtime across x86-64 (AVX2, AVX-512), Arm (NEON), `wasm32` SIMD, and experimental Apple AMX without impure `-march=native` builds ([pulp GitHub](https://github.com/sarah-quinones/pulp)).
- **Broad Solver Coverage & `no_std`:** Supports LU (partial & full pivoting), QR, Cholesky/LDL, SVD, eigendecomposition, sparse solvers, matrix-free iterative solvers, and `no_std` builds.
- **Rayon-Native Parallelism:** Shares the host application's Rayon thread pool (`Par::rayon(...)`) or runs single-threaded cleanly, eliminating OpenBLAS/OpenMP thread-pool oversubscription.

## 3. Open Research Questions for Dedicated Run

- Audit `faer` v0.23+ compile times, binary size impact on `wasm32-unknown-unknown` and Android `.so` targets, and ergonomics of interop with `ndarray` / `nalgebra` / `burn`.
- Benchmark `faer` vs. OpenBLAS 0.3.33 and Accelerate across representative `id` / analytics / simulation matrix sizes (including small-matrix crossover thresholds).
