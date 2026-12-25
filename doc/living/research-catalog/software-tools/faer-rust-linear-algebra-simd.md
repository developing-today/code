# `faer` & `gemmkit`: Pure-Rust Dense Linear Algebra & `pulp` SIMD Dispatch

- **Status**: `r2` (researched)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Epistemic Classification

Pure-Rust dense linear algebra eliminates C/Fortran toolchain friction (`gfortran`, cross-compiling OpenBLAS/LAPACK) and unlocks clean static builds for Linux, Android NDK, and `wasm32`. However, the August 2026 **`tenferro-rs` CPU backend audit** (`#1660`) and inspection of **`faer` v0.24.0** expose two architectural realities that govern adoption: (1) **`faer` is a single-maintainer project** whose active development migrated to Codeberg (leaving GitHub as an unmonitored mirror) and whose `v0.24` fast GEMM path (`private-gemm-x86`) is **`x86_64`-only**—running a portable BLIS-style fallback on `aarch64` after pre-0.22 NEON kernels were removed; and (2) **`gemmkit` (`0.1.x`)** fills the `aarch64 NEON` and `wasm32 simd128` GEMM gap with a **zero-copy `faer` adapter**, making a **replaceable backend trait** over `faer` + `gemmkit` (or FFI BLAS/LAPACK on HPC nodes) far safer than hard-wiring application code to `faer` internals ([`sarah-quinones/faer-rs`](https://github.com/sarah-quinones/faer-rs), [`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).

| Epistemic Tier | Statements Grounded in This Review |
| :------------- | :--------------------------------- |
| **Verified Facts** | `faer` (MIT, `v0.24.0`, workspace crates `faer`, `faer-traits`, `faer-macros`, `faer-ffi`, `faer-no-std-test`) migrated development to Codeberg, leaving GitHub (`sarah-quinones/faer-rs`) as a mirror ([`sarah-quinones/faer-rs`](https://github.com/sarah-quinones/faer-rs)). Per `tensor4all/tenferro-rs#1660` (Aug 12, 2026), `faer` has effectively one main developer (~268 commits vs. 14 for the second contributor), external GitHub PRs are stalled, and the maintainer explicitly rejects LLM-generated code (`#256`); in `faer 0.24`, the fast GEMM path (`private-gemm-x86`) targets `x86_64` (AVX-512 / AVX2+FMA runtime-dispatched), while ARM64 executes a portable BLIS-style fallback because pre-0.22 NEON support was removed ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). `gemmkit (0.1.x)` implements GEMM (`gemm`, `gemm_i8`, `gemm_cplx`) for `x86_64` (FMA/AVX-512F/VNNI/BF16), `aarch64 NEON`, and `wasm32 simd128` with a zero-copy `faer` adapter ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). `faer`'s SVD/EVD reductions use single-pass fused kernels based on Van Zee et al. (ACM TOMS 2012), whereas OpenBLAS ships netlib reference LAPACK plus select parallel rewrites (`getrf`, `potrf`, `laed3`) ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). |
| **Vendor / Ecosystem Claims** | `tenferro-rs#1660` reports that `pulp` is the standard Rust runtime CPU-dispatch layer (since Rust lacks language-level dynamic dispatch), that LLVM already assembles `aarch64 SME` (`AArch64SMEInstrInfo.td`, `MachineSMEABIPass`) usable via `asm!` + `SMSTART`/`SMSTOP`, and that `aarch64 SVE` `stdarch` intrinsics (`generated.rs`, 2.3 MB) remain nightly-only after ~5 years even though `#[target_feature(enable = "sve")]` is stable ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). |
| **Speculation & Open Questions** | Exact `f32`/`f64` GFLOP/s throughput and stripped `.wasm` / Android `.so` binary-size deltas between `faer 0.24`, `faer + gemmkit`, and OpenBLAS/BLIS on our target hardware (`x86_64` AVX-512, Apple Silicon/Android ARM64 NEON, `wasm32 simd128`) require local benchmarking. Long-term maintenance velocity of `gemmkit (0.1.x)` and whether `-C target-feature=+sme` works cleanly on stable `rustc` remain open verification items ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). |

## 2. Architecture, SIMD Dispatch & Kernel Mechanics

### 2.1 Pure-Rust & FFI Linear Algebra Landscape

| Backend / Crate | Scope | Architecture & SIMD Dispatch | Bus Factor & Governance | Best Fit |
| :-------------- | :---- | :--------------------------- | :---------------------- | :------- |
| **`faer` (`0.24.0`)** | Full dense BLAS + LAPACK decompositions (LU, QR, Cholesky, SVD, EVD, sparse, iterative CG, `no_std` core, `faer-ffi`) | `x86_64` AVX-512 / AVX2+FMA via `private-gemm-x86` + `pulp` runtime dispatch; **portable BLIS-style fallback on `aarch64`** (no hand-tuned NEON in 0.24) | Single primary maintainer (Codeberg primary; GitHub mirror unmonitored) | `x86_64` pure-Rust decompositions (QR/SVD/EVD) and `no_std` / C-free builds where `aarch64` GEMM is not the hot bottleneck |
| **`gemmkit` (`0.1.x`)** | GEMM only (`gemm`, `gemm_i8`, `gemm_cplx`) | `x86_64` (FMA, AVX-512F, VNNI, BF16), **`aarch64 NEON`**, **`wasm32 simd128`**; includes **zero-copy `faer` adapter** | Young `0.1.x` crate; assess maintenance before deep lock-in | Accelerating `aarch64` (Android/Apple Silicon) and `wasm32` GEMM alongside `faer` decompositions |
| **`matrixmultiply`** | GEMM only (`sgemm`, `dgemm`) | `x86_64` / `aarch64` | Mature, minimal, low-churn crate | Lightweight fallback GEMM when `gemmkit` or `faer` is unnecessary |
| **OpenBLAS / BLIS / Intel MKL (FFI)** | Full BLAS + LAPACK (`cblas-sys` / `lapack`) | Hand-tuned assembly for `x86_64` & `aarch64` (OpenBLAS lacks fused LAPACK kernels; MKL optimizes memory-bound LAPACK on `x86_64`) | Broad institutional / community maintenance | High-throughput HPC servers where C/Fortran FFI and dynamic linking are acceptable |

### 2.2 Fused LAPACK Kernels vs. Memory-Bound BLAS1/2

Why does `faer` often rival or beat OpenBLAS on decompositions (SVD, EVD, QR) even when OpenBLAS has mature assembly GEMM?

- **Single-Pass Fused Kernels**: `faer` implements fused reduction kernels from Van Zee et al. (*"Families of Algorithms for Reducing a Matrix to Condensed Form"*, ACM TOMS 2012), combining multiple memory-bound BLAS1/2 sweeps (Householder reflections, `gemv`/`axpy` updates) into a single cache-resident pass ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
- **OpenBLAS Reference LAPACK Bottleneck**: OpenBLAS delegates most LAPACK routines to netlib reference code (`lapack-netlib/`) with only select parallel rewrites (`getrf`, `potrf`, `laed3`), leaving routines like `DGEQP3` memory-bandwidth-bound. Intel MKL and newer LAPACK 3.12 (`*geqp3rk`) adopt similar fusion/blocking strategies ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
- **Dynamic Dispatch via `pulp`**: Because Rust has no built-in runtime multiversioning syntax, `faer` relies on **`pulp`** to dispatch SIMD microkernels at runtime based on CPU feature detection (`is_x86_feature_detected!`), avoiding separate binaries per microarchitecture while preserving zero-cost monomorphization inside each dispatched kernel.

### 2.3 Rust `aarch64` SIMD, SVE & SME Toolchain Constraints

Per `tenferro-rs#1660`, engineers planning ARM64 linear algebra in Rust face sharp toolchain boundaries:

- **NEON (`aarch64`)**: Stable since Rust 1.61, but lacks hardware masked loads (requiring scalar tails or aligned over-reads) and lacks `stdarch` FPCR control intrinsics (denormals-are-zero / flush-to-zero requires a few lines of inline `asm!`).
- **SVE**: `#[target_feature(enable = "sve")]` is stable, yet `stdarch`'s auto-generated ACLE intrinsics (`generated.rs`, 2.3 MB) remain nightly-only after ~5 years—and **Apple Silicon does not implement SVE**, making SVE an HPC-ARM-only investment.
- **SME (Scalable Matrix Extension)**: LLVM already supports SME assembly and ZA lazy save/restore (`MachineSMEABIPass`), but Rust has unstable `target_feature` and no `stdarch` intrinsics; access today requires inline `asm!` with manual `SMSTART`/`SMSTOP` streaming-mode management on Neoverse V2+ or QEMU SME emulation.

## 3. Trade-Offs, Failure Modes & Operational Pitfalls

1. **Silent `aarch64` GEMM Regression in `faer 0.24`**: Teams upgrading from pre-0.22 `faer` or porting `x86_64` benchmarks to Apple Silicon / Android ARM64 can hit unexpected GEMM slowdowns because `private-gemm-x86` is `x86_64`-only. Always route hot ARM64/`wasm32` GEMM through `gemmkit`'s zero-copy `faer` adapter or an FFI BLAS backend, and benchmark per target architecture.
2. **Upstream Governance & Bus-Factor Exposure**: Because `faer` has a single primary maintainer on Codeberg and unreviewed GitHub mirror PRs, urgent upstream patches (e.g., new SIMD targets or compiler breakages) cannot be assumed to land quickly. Isolate `faer` behind a narrow internal `LinalgBackend` trait (matching `tenferro-linalg`'s dual `faer_linalg` / `lapack_linalg` architecture).
3. **Floating-Point Reproducibility & FMA Contraction**: Bitwise equality across `faer`, `gemmkit`, and OpenBLAS/LAPACK is impossible due to FMA contraction order and parallel reduction trees. Differential test suites must use **tolerance-based residual checks** ($\|Ax - b\| / (\|A\|\|x\| + \|b\|) < \epsilon$) against a deterministic reference oracle ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
4. **`wasm32` Binary Size & `simd128` Gating**: Enabling full `faer` decompositions in a browser `.wasm` bundle increases code size via generic monomorphization across scalar types (`f32`, `f64`, `c32`, `c64`); restrict Wasm builds to `f32` (or `gemmkit` alone when only matmul/quantized `i8` GEMM is needed) and compile with `-C target-feature=+simd128`.

## 4. Benchmarks, Performance & Cross-Platform Implications

- **`x86_64` Desktop & Server**: `faer 0.24` (`private-gemm-x86` + `pulp` AVX2/AVX-512 + fused TOMS 2012 SVD/EVD) delivers strong pure-Rust performance without C/Fortran build complexity; compare directly against Intel MKL (not just OpenBLAS) when tuning memory-bound LAPACK workloads.
- **Android ARM64 & Apple Silicon**: Pair `gemmkit` (`aarch64 NEON`, including `gemm_i8` for quantized edge inference) with `faer` for decompositions, or evaluate Apple Accelerate on macOS/iOS when FFI is permitted.
- **Browser / `wasm32`**: `gemmkit`'s `wasm32 simd128` backend and `faer`'s `no_std`-friendly core (`faer-no-std-test`) make client-side dense linear algebra viable in browsers without Emscripten/Fortran hacks, provided monomorphized types are kept narrow.

## 5. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id`**: Keep any future embedding similarity, local semantic-search projection, or vector-index math in `id` behind a thin `LinalgBackend` trait: use **`gemmkit`** (`gemm` / `gemm_i8`) for `x86_64` + `aarch64 NEON` + `wasm32 simd128` matrix multiplies (eliminating Android NDK OpenBLAS packaging), and reach for `faer` only when SVD/QR/Cholesky decompositions are explicitly needed.
- **Roc**: Expose dense matrix/vector ops in Roc platforms through opaque handle-based host functions backed by `gemmkit` / `faer`, keeping Roc application code independent of whether the host executes `x86_64` AVX-512, ARM64 NEON, or `wasm32 simd128`, and enforcing tolerance-based property tests across targets.
- **Launchpad**: For any local diagnostics, anomaly detection, or layout/signal-processing math in Launchpad, prefer pure-Rust `gemmkit` / `faer` over FFI OpenBLAS so single-command `cargo build` and Nix derivations stay free of Fortran/C cross-compilation failures.
- **Super**: Add a three-target (`x86_64` AVX2/AVX-512, `aarch64` NEON, `wasm32 simd128`) microbenchmark job in Super comparing `faer 0.24`, `faer + gemmkit`, and OpenBLAS on `f32`/`f64`/`i8` GEMM and QR/SVD, plus stripped `.wasm` and Android `.so` size tracking.
- **Fleet**: On `fleet` edge nodes (mixed `x86_64` and ARM64 homelab/cloud servers), avoid shipping `faer` alone for ARM64-heavy GEMM workloads; pair `faer` with `gemmkit` (or system BLAS on dedicated `x86_64` compute nodes) and verify `pulp` runtime feature dispatch inside container sandboxes.

## 6. Related Catalog Entries

- [OpenBLAS vs. BLIS & Faer: SIMD GEMM & Dynamic Dispatch](../software-tools/openblas-blis-faer-simd-gemm-dispatch.md)

## 7. Primary Citations

- [`sarah-quinones/faer-rs` — Pure-Rust Linear Algebra Foundation (`v0.24.0`, MIT, Codeberg migration notice)](https://github.com/sarah-quinones/faer-rs)
- [`tensor4all/tenferro-rs` Issue #1660 — Long-term: CPU linalg backend strategy — pure-Rust BLAS+LAPACK evaluation (`faer` / `gemmkit` / fused kernels / SME) (Aug 12, 2026)](https://github.com/tensor4all/tenferro-rs/issues/1660)
