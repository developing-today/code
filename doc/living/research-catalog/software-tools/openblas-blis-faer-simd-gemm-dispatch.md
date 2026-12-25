# OpenBLAS vs. BLIS & Faer: SIMD GEMM Microkernels, Threading & Dynamic Dispatch

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Overview

Dense matrix multiplication (`GEMM`) and `LAPACK` decompositions dominate numerical computing, local ML inference, and physics/simulation workloads. Choosing between **OpenBLAS** (C/assembly GotoBLAS lineage), **BLIS**, and pure-Rust libraries (**`faer`**, **`gemmkit`**) hinges on four engineering dimensions: runtime CPU microarchitecture dispatch, thread-pool oversubscription, `aarch64` NEON/SVE/SME coverage, and whether memory-bound `LAPACK` kernels are fused.

## Verified Architecture, Failure Modes & 2026 Ecosystem State

### 1. OpenBLAS: `DYNAMIC_ARCH`, Thread Oversubscription & Buffer Limits

- **Runtime Dispatch (`DYNAMIC_ARCH=1`)**: Building OpenBLAS with `DYNAMIC_ARCH=1` bundles multiple CPU-specific assembly kernels into one binary; at runtime, `OPENBLAS_CORETYPE` (e.g., `Haswell`) overrides auto-detection and `openblas_get_corename()` reports the active kernel ([OpenBLAS USAGE.md](https://github.com/OpenMathLib/OpenBLAS/blob/develop/USAGE.md), [OpenBLAS build_system.md](https://github.com/OpenMathLib/OpenBLAS/blob/develop/docs/build_system.md)).
- **Thread Oversubscription**: Calling multi-threaded OpenBLAS from an already multi-threaded application (Rayon, Tokio blocking pools, or pthreads) causes severe contention. OpenBLAS explicitly recommends setting `OPENBLAS_NUM_THREADS=1`, calling `openblas_set_num_threads(1)`, building with `USE_THREAD=0`, or matching an OpenMP host with `USE_OPENMP=1` ([OpenBLAS USAGE.md](https://github.com/OpenMathLib/OpenBLAS/blob/develop/USAGE.md)).
- **Affinity & Buffer Traps**: Disable aggressive thread-pinning conflicts via `OPENBLAS_MAIN_FREE=1` (or `NO_AFFINITY=1` at build time). On high-core-count servers, exceeding OpenBLAS's compiled `NUM_THREADS` / `NUM_BUFFERS (MAX_CPU_NUMBER * 2)` limit terminates the process with _"tried to allocate too many memory regions"_ or causes allocation errors when runtime threads exceed build limits ([OpenBLAS USAGE.md](https://github.com/OpenMathLib/OpenBLAS/blob/develop/USAGE.md), [OpenBLAS Issue #5639](https://github.com/OpenMathLib/OpenBLAS/issues/5639)).
- **LAPACK Bandwidth Ceiling**: OpenBLAS embeds netlib reference `LAPACK` (`lapack-netlib/`) with only select parallel rewrites (`getrf`, `potrf`, `laed3`), leaving memory-bound routines like `DGEQP3` bandwidth-limited compared to fused-kernel designs or Intel MKL on `x86_64` ([tenferro-rs #1660](https://github.com/tensor4all/tenferro-rs/issues/1660)).

### 2. Pure-Rust Landscape (`faer` 0.24, `gemmkit` & ARM64 Reality in 2026)

An August 2026 technical audit of CPU linear-algebra backends highlights critical nuances before standardizing on pure-Rust BLAS ([tenferro-rs #1660](https://github.com/tensor4all/tenferro-rs/issues/1660)):

| Backend               | x86_64 SIMD                                                | ARM64 (`aarch64`) SIMD                                                                  | Wasm32 SIMD          | Key Trade-Off                                                                                                             |
| --------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------------------- | -------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| **OpenBLAS**          | Hand-tuned ASM (`DYNAMIC_ARCH`)                            | Hand-tuned NEON/SVE ASM                                                                 | No native Wasm ASM   | C/Fortran build toolchain; thread oversubscription & buffer limits                                                        |
| **`faer` 0.24**       | Runtime-dispatched AVX-512 / AVX2+FMA (`private-gemm-x86`) | **No hand-tuned aarch64 kernels** (portable BLIS-style fallback; pre-0.22 NEON removed) | Portable fallback    | Fused single-pass SVD/EVD kernels (Van Zee et al. 2012); single maintainer, moved to Codeberg (GitHub mirror unmonitored) |
| **`gemmkit` (0.1.x)** | FMA / AVX-512F / VNNI / BF16                               | Hand-tuned **aarch64 NEON**                                                             | **`wasm32 simd128`** | GEMM-only, ships zero-copy `faer` adapter                                                                                 |

- **Rust `aarch64` SIMD Status**: `NEON` intrinsics are stable (since Rust 1.61), `SVE` intrinsics remain nightly-only/incomplete, `SME` (`target_feature`) is unstable, and **`pulp`** is the standard Rust abstraction for runtime dynamic CPU dispatch ([tenferro-rs #1660](https://github.com/tensor4all/tenferro-rs/issues/1660)).

## Concrete Relevance to `id`, Android & Wasm

- **Desktop / Homelab Linux (`x86_64` / ARM64 servers)**: Pin `OPENBLAS_NUM_THREADS=1` inside Rayon/async worker pools and verify `NUM_THREADS` compile limits on high-core Threadripper/EPYC hosts.
- **Android ARM64 & Browser Wasm32**: Do not assume `faer 0.24` alone delivers peak ARM64 GEMM; pair `faer` (for high-level fused decompositions) with `gemmkit`'s `aarch64 NEON` and `wasm32 simd128` adapter or an NDK r28 16 KB-aligned native BLAS ([Faer Pure-Rust Linear Algebra (Starter Draft)](../software-tools/faer-rust-linear-algebra-simd.md)).

## Related Catalog Entries

- [Faer Pure-Rust Linear Algebra & Pulp SIMD Dispatch (Starter Draft)](../software-tools/faer-rust-linear-algebra-simd.md)
- [Android 16 KB Memory Page Sizes & NDK ELF Alignment](../topics-concepts/android-16kb-page-size-ndk-elf-alignment.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## Sources

- [OpenBLAS USAGE.md (GitHub)](https://github.com/OpenMathLib/OpenBLAS/blob/develop/USAGE.md)
- [OpenBLAS build_system.md (GitHub)](https://github.com/OpenMathLib/OpenBLAS/blob/develop/docs/build_system.md)
- [OpenBLAS Issue #5639 — Thread/memory allocation error on high core counts (Feb 2026)](https://github.com/OpenMathLib/OpenBLAS/issues/5639)
- [tensor4all/tenferro-rs Issue #1660 — CPU linalg backend strategy audit (Aug 12, 2026)](https://github.com/tensor4all/tenferro-rs/issues/1660)
