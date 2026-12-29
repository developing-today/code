---
slug: openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026
title: "OpenBLAS 0.3.30–0.3.31 (Jan 2026) vs. Pure-Rust faer 0.24, OxiBLAS & colmat: Zero-FFI Linear Algebra, Thread-Pool Isolation & JOSS 2026"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - faer-024-vs-openblas-0331-for-rust-ml-and-nix-packaging.md
---

# `OpenBLAS 0.3.30`–`0.3.31` (Jan 2026) vs. Pure-Rust `faer 0.24`, `OxiBLAS` & `colmat`: Zero-FFI Linear Algebra, Thread-Pool Isolation & JOSS 2026

## Summary

While **`OpenBLAS`** (`0.3.30` Jun 2025 / **`0.3.31`** Jan 16, 2026) continues adding modern CPU auto-detection (Intel Arrow Lake & Lunar Lake, Apple M4 / Linux Apple M SoCs, AmpereOne, RISC-V, LoongArch64), 2026 marks a genuine inflection point for **pure-Rust BLAS/LAPACK**: **`faer 0.24.4`** (Jun 2026, MIT, 812K monthly downloads, published in JOSS Jul 1, 2026), **`OxiBLAS`** (custom ARM64 NEON `4x6` kernels matching/beating OpenBLAS on Apple M3), and **`colmat`** (faer fork validated nightly against LAPACK `3.12` with caller-owned `threadteam` pools) now deliver competitive dense and sparse performance with **zero C/Fortran FFI or global thread-pool contention**.

## Architecture & Evolution

- **`OpenBLAS 0.3.30`–`0.3.31` (2025–2026)**:
  - `0.3.30` (Jun 19, 2025): Intel Arrow Lake & Apple M4 core/cache detection, LLVM `flang-new` detection, GCC 15 MinGW fix, improved parallel GEMM workload partitioning.
  - `0.3.31` (Jan 16, 2026): Intel Core Ultra 200V ("Lunar Lake"), AmpereOne, Linux Apple M SoC auto-detection, and RISC-V/ARM64 optimizations.
- **Pure-Rust Alternatives in 2026**:
  - **`faer` (`0.24.4`, Jun 24, 2026; JOSS `10.21105/joss.06099` Jul 1, 2026)**: Pure-Rust dense + sparse linear algebra (`MSRV 1.84`, ~96K SLoC, used by 728 crates). Community benchmarks report `faer` ~21% faster than OpenBLAS on Apple M1 and within ~5% on x86 (with experimental Apple AMX closing most of the gap to Accelerate) plus sparse LLT outperforming CHOLMOD/MKL in reported tests; optimized for medium/large matrices (`nalgebra` remains stronger for tiny `<20`-element matrices).
  - **`OxiBLAS` (`SciRS2`)**: Pure-Rust BLAS/LAPACK using NEON `4x6` micro-kernels, `PRFM` software prefetching, `3M` complex GEMM (`88.95 Gflop/s` single-thread CGEMM), and 2D blocked parallelism (`130.8 Gflop/s` `f64` / `324.3 Gflop/s` `f32` on M3, `100–118%` of OpenBLAS single-core GEMM).
  - **`colmat` (`tensor4all` stack, Dec 2026)**: Fork of `faer` validated nightly against **LAPACK 3.12**, zero steady-state allocations, bitwise reproducible at fixed thread count, and **no hidden global thread pool** (caller passes an explicit `threadteam` token so BLAS never fights OpenMP/MPI/rayon).

## Design Trade-Offs & Failure Modes

- **FFI & Packaging Friction with `OpenBLAS`**: Linking C/Fortran OpenBLAS complicates cross-compilation (Nix, Android `16 KB` page alignment, Wasm) and risks OpenMP/pthreads oversubscription when called from `rayon`.
- **Small-Matrix & Vendor-Accelerator Gaps**: Pure-Rust `faer` focuses on medium/large matrices, and vendor-proprietary accelerators (Apple Accelerate AMX, Intel MKL on select Zen/Intel workloads) can still lead on specialized hardware.

## Cross-Platform, Wasm & Android Implications

- Pure-Rust `faer` / `OxiBLAS` compile cleanly to Linux x86-64, ARM64 Android, Apple Silicon, and Wasm via `cargo` with zero external `.so` / Fortran runtime dependencies.

## Concrete Relevance to `developing-today/code`

- **Rust Math & Nix Cross-Builds**: Evaluate **[pure-Rust `faer 0.24` vs. `OpenBLAS 0.3.31` for zero-FFI Rust math & Nix cross-builds](faer-024-vs-openblas-0331-for-rust-ml-and-nix-packaging.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenBLAS 0.3.30` (Jun 19, 2025) & `0.3.31` (Jan 16, 2026) hardware support, `faer 0.24.4` (Jun 24, 2026, MIT, MSRV `1.84`, 812K/mo downloads, JOSS `10.21105/joss.06099` Jul 1, 2026), `colmat`'s LAPACK `3.12` nightly testing and explicit `threadteam` architecture (Dec 2026), and `arxiv:2606.19213v1` (Jun 17, 2026) Rust sparse-kernel evaluation are verified from Phoronix, Lib.rs, JOSS, `tensor4all.org`, and arXiv.
- **Self-Reported / Community Benchmarks**: M1/M3/Zen-5 speedups for `faer`, `OxiBLAS`, and `colmat` vs. OpenBLAS/MKL are author- or community-reported; benchmark on target hardware before switching.

## Primary Citations

- [Phoronix — `OpenBLAS 0.3.31` Released (Lunar Lake, AmpereOne, ARM64/RISC-V, Jan 16, 2026)](https://www.phoronix.com/news/OpenBLAS-0.3.31)
- [Phoronix — `OpenBLAS 0.3.30` Released (Arrow Lake, Apple M4, `flang-new`, Jun 19, 2025)](https://www.phoronix.com/news/OpenBLAS-0.3.30)
- [Lib.rs — `faer` (`0.24.4`, Jun 24, 2026, MIT, Pure-Rust Linear Algebra)](https://lib.rs/crates/faer)
- [JOSS — `Faer`: A Linear Algebra Library for Rust (`10.21105/joss.06099`, Jul 1, 2026)](https://discovery.researcher.life/article/faer-a-linear-algebra-library-for-the-rust-programming-language/61147eecd04f3a53a1a74aea249f031e)
- [`tensor4all` Rust Stack — `colmat` & `threadteam` Explicit Execution (Dec 2026)](https://tensor4all.org/tensor4all-meta/stack/)
- [arXiv `2606.19213` — Evaluating Rust for Sparse Matrix Kernels in Scientific Computing (Jun 17, 2026)](https://arxiv.org/html/2606.19213v1)
