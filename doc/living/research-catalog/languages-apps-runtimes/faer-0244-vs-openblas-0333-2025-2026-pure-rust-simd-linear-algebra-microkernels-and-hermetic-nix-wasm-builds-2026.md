# `faer` (`0.22`–`0.24.4`, 2025–2026) vs. OpenBLAS (`0.3.30`–`0.3.33`): Pure-Rust SIMD Linear Algebra, Microkernels, and Hermetic Nix/Wasm Builds

- **Tier**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [`faer` 0.24.4 Pure-Rust SIMD Linear Algebra vs. OpenBLAS for Nix and Wasm](./starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026.md)
- **Related Catalog Entries**:
  - [OpenBLAS 0.3.30–0.3.33 Wasm128, Apple M4 SME, Dynamic Arch & Fork Fixes](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
  - [Google Highway 1.4.0 vs. Rust `pulp` and OpenBLAS for SIMD Kernels](./google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter.md)

## Executive Summary

**`faer`** (MIT license, latest **`0.24.4`** on June 24, 2026, ~812K monthly downloads / 2.6M per 90 days across 728 dependent crates, MSRV Rust 1.84) is a pure-Rust linear algebra library providing low-level BLAS/LAPACK-class routines and a high-level matrix API with zero Fortran or C dependencies ([Lib.rs — faer](https://lib.rs/crates/faer); [Are We Learning Yet — Scientific Computing](https://www.arewelearningyet.com/scientific-computing/)). For teams building hermetic **Nix**, **Wasm**, **Android**, or statically linked `musl` binaries, `faer` eliminates the cross-compilation, `gfortran`, and dynamic-library (`openblas-src` / `libopenblas.so`) operational friction of OpenBLAS while delivering transparent runtime SIMD dispatch on x86/x86-64 and AArch64.

## Architecture & Ecosystem Position (`2025`–`2026`)

1. **Arbitrary-Stride General Matrix Layout**:
   - Unlike classic Fortran BLAS (which assumes column-major contiguous storage with unit stride in one dimension), `faer` operates natively on matrices with arbitrary row and column strides — avoiding hidden temporary copies when slicing views or interoperating with `ndarray`/`nalgebra` via **`faer-ext 0.8.0`** ([Are We Learning Yet](https://www.arewelearningyet.com/scientific-computing/)).
2. **Microkernel Strategy & Transparent Runtime SIMD**:
   - Built atop the author's `pulp` SIMD abstraction, `faer` dispatches dynamically at runtime across x86/x86-64 (SSE/AVX2/AVX-512) and AArch64 (NEON) microkernels with built-in multithreading — achieving competitive GEMM, LU, QR, Cholesky, and SVD throughput without requiring users to compile per-CPU-target binaries.
3. **Zero External BLAS Dependency in Research & Production**:
   - Recent late-2026 scientific Rust crates (e.g., `p2a-core` citing `faer 0.22` in [arXiv:2612.11415v1, Dec 8, 2026](https://arxiv.org/html/2612.11415v1)) explicitly adopt `faer` to avoid external BLAS/LAPACK FFI and soundness hazards seen in older `ndarray` bridges.
   - Note that the Rust project's 2026 goals deliberately declined to bless a single "NumPy for Rust" array crate, keeping `faer`, `ndarray`, and `nalgebra` interoperable via `faer-ext` rather than monolithic ([Are We Learning Yet](https://www.arewelearningyet.com/scientific-computing/)).

## Comparison: `faer 0.24.4` vs. OpenBLAS `0.3.33` (`openblas-src 0.10.16`)

| Dimension                     | `faer 0.24.4` (Pure Rust)                                                          | OpenBLAS `0.3.30`–`0.3.33` (C/Assembly/Fortran)                                   |
| :---------------------------- | :--------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- |
| **Build & Cross-Compilation** | Pure `cargo build` (trivial for Nix, `musl`, Android NDK, Wasm)                    | Requires C/Fortran toolchain (`openblas-src 0.10.16`) or system `libopenblas.so`  |
| **Hardware Acceleration**     | Runtime SIMD dispatch on x86-64 & AArch64 (`pulp` microkernels)                    | Hand-tuned assembly including Apple M4 SME, ARM SVE, `bfloat16`/`fp16`, `wasm128` |
| **Fork & Threading Safety**   | Standard Rust threadpool (`rayon`), no hidden C global fork-GEMM locks             | Historically prone to `fork()` GEMM hangs (mitigated in `0.3.30`–`0.3.33`)        |
| **Compile Time & Crate Size** | ~96K SLoC / 2.5 MB crate; heavy generic monomorphization if many scalar types used | Fast Rust wrapper compile (`blas 0.23.0`), heavier C/Fortran native build         |
| **Best Fit**                  | Default choice for Rust apps (`id`, `fleet`, Wasm/Android/Nix hermetic builds)     | Peak HPC throughput on Apple M4 SME / SVE / `bf16` or C/Python/Fortran stacks     |

_Cross-reference: See [OpenBLAS 0.3.30–0.3.33](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md) and [Google Highway vs. `pulp` & OpenBLAS](./google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter.md)._

## Concrete Relevance to `developing-today/code`

- **Default to `faer 0.24.4` for Rust Numerical Workloads**: Whenever `id`, `fleet`, or `atlas` needs embeddings math, least-squares fitting, or matrix decompositions in Rust, `faer` keeps Nix derivations 100% pure-Rust and avoids shipping `libopenblas.so` or `gfortran` runtime libraries.
- **Keep OpenBLAS `0.3.33+` for Specialized Accelerator Kernels**: Reach for OpenBLAS only when benchmarking proves Apple M4 SME, ARM SVE, or `bfloat16` assembly kernels deliver a material win over `faer` on target hardware.

## Primary Sources

- [`faer` 0.24.4 — Lib.rs Crate Overview](https://lib.rs/crates/faer)
- [Are We Learning Yet — Numerical & Scientific Computing (`faer`, `faer-ext`, `openblas-src`)](https://www.arewelearningyet.com/scientific-computing/)
- [arXiv:2612.11415v1 — Pure-Rust `faer` Usage Without External BLAS (Dec 8, 2026)](https://arxiv.org/html/2612.11415v1)
