---
slug: openblas-0334-vs-oxiblas-pure-rust-simd-sve-sme2-2026
title: "Linear Algebra in 2026: OpenBLAS (0.3.30–0.3.34) vs. OxiBLAS (Pure-Rust BLAS/LAPACK with AVX-512, SME2 & Wasm SIMD128)"
category: software-tools
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - oxiblas-vs-openblas-wasm-simd128-benchmark.md
  - ../crosscutting/latency-ladder.md
---

# Linear Algebra in 2026: `OpenBLAS` (`0.3.30`–`0.3.34`) vs. `OxiBLAS` (Pure-Rust BLAS/LAPACK with AVX-512, SME2 & Wasm SIMD128)

## Summary

In 2026, **`OpenBLAS` (`0.3.30` -> `0.3.34`)** remains the ubiquitous C/Fortran BLAS backbone for HPC and Python/NumPy stacks, while pure-Rust linear algebra expanded dramatically with **`OxiBLAS`** (`cool-japan/oxiblas`, built for the SciRS2 ecosystem)—delivering zero-C/Fortran BLAS, LAPACK, sparse solvers, and `einsum` across `x86_64` AVX-512, `AArch64` NEON/SME2, and **`wasm32` `SIMD128`**.

## Architecture & Evolution

- **`OpenBLAS` (`0.3.30`–`0.3.34`, 2026)**:
  - Shipped steady 2026 releases across `openSUSE Tumbleweed` (`0.3.33`), `EasyBuild` (`0.3.31`/`0.3.32`), and `Alliance Canada` (`0.3.34`, Nov 2026).
  - Key 2026 maintenance fixes focused on **Arm64 non-SVE `DDOT` kernels** (`0.3.32`), **`AVX512-FP16`** corrections, and **LLVM + NumPy `aarch64`** test parity (`0.3.30`/`0.3.32`).
- **`OxiBLAS` (`cool-japan/oxiblas`, Pure Rust BLAS/LAPACK)**:
  - Zero C/C++/Fortran in runtime dependencies; custom `core::arch` SIMD covering `SSE4.2`, `AVX2/FMA`, `AVX-512F`, `NEON`, opt-in **Apple M4 `SME2`** (512-bit streaming vector length), nightly `SVE` (`sve_dot`/`sve_axpy`), and **`wasm32` `SIMD128`**.
  - Includes a `RuntimeAutoTuner` for block sizing, multifrontal sparse Cholesky/LU, Lanczos/Arnoldi/truncated SVD, and tensor `einsum`.

## Design Trade-Offs & Failure Modes

- **`OxiBLAS` CBLAS ABI Sharp Edges (`README`)**:
  - **No `cblas_xerbla`**: Invalid arguments are silent no-ops instead of reporting errors/aborting.
  - **`#[no_mangle]` Symbol Hijacking**: Linking `oxiblas-blas` exports unmangled `cblas_*` symbols that bind _every_ `cblas_*` call in the binary—even if another BLAS (`OpenBLAS`) is also linked.
  - **No `ILP64` & C Enum UB**: `cblas_i?amax` returns 32-bit `int`, and passing out-of-range integer values from C into `#[repr(C)]` Rust enums is UB.
  - **Early Hardware Coverage**: `OxiBLAS`'s `SME2` backend was tested primarily under QEMU (with early unit tests passing on Apple M4 Pro except macOS FP status flags), and nightly `SVE` kernels are not yet wired into main BLAS routines.
- **`OpenBLAS` Build & Cross-Compile Friction**: Requires C/Fortran toolchains and careful `pthreads` vs. OpenMP selection (`openblas_pthreads`), complicating static Android/Wasm builds.

## Cross-Platform, Wasm & Android Implications

- `OxiBLAS` compiles natively to **`wasm32` (`SIMD128`)** and Android without a Fortran cross-compiler, whereas `OpenBLAS` requires NDK/native C/Fortran builds and cannot run directly in Wasm.

## Concrete Relevance to `developing-today/code`

- **Rust Numerics & Wasm Builds**: Use `OpenBLAS 0.3.34+` (`pthreads` variant) for native Linux HPC/Python workloads where C/Fortran is already packaged in Nix, and benchmark **[`OxiBLAS` vs. `OpenBLAS` on `AVX2`/`NEON`/`wasm32` `SIMD128`](oxiblas-vs-openblas-wasm-simd128-benchmark.md)** for portable pure-Rust crates (keeping `oxiblas-blas` isolated from binaries that also link `OpenBLAS`).

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenBLAS` `0.3.30`–`0.3.34` releases, Arm64 non-SVE `DDOT` / `AVX512-FP16` / LLVM `aarch64` NumPy fixes (`EasyBuild`, `openSUSE`, `Alliance Canada`, Jul–Nov 2026) and `OxiBLAS` SIMD targets, `SME2` QEMU/M4 Pro status, nightly `SVE` status, `wasm32` `SIMD128`, sparse/einsum features, and CBLAS caveats (no `cblas_xerbla`, no `ILP64`, `#[no_mangle]` symbol collision, `#[repr(C)]` enum UB) are verified from `github.com/cool-japan/oxiblas`, `docs.easybuild.io`, and `docs.alliancecan.ca`.

## Primary Citations

- [GitHub — `cool-japan/oxiblas`: Pure-Rust BLAS/LAPACK, SIMD/SME2/Wasm & CBLAS Caveats](https://github.com/cool-japan/oxiblas)
- [EasyBuild Release Notes — `OpenBLAS` `0.3.30`–`0.3.32` Arm64/AVX512-FP16 Fixes (Oct 30, 2026)](https://docs.easybuild.io/release-notes/)
- [Alliance Canada Software Catalog — `OpenBLAS 0.3.34` (Nov 8, 2026)](https://docs.alliancecan.ca/wiki/Available_software/fr)
