---
slug: faer-024-vs-openblas-0331-for-rust-ml-and-nix-packaging
title: "Comparing Pure-Rust faer 0.24 vs. OpenBLAS 0.3.31 for Zero-FFI Rust Math & Nix Cross-Builds"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md
---

# Comparing Pure-Rust `faer 0.24` vs. `OpenBLAS 0.3.31` for Zero-FFI Rust Math & Nix Cross-Builds

- **Related Deep Dive**: [`openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md`](./openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

For numerical, embedding, and local ML workloads in `developing-today/code`, choosing between **pure-Rust `faer 0.24.4`** (Jun 2026, MIT) and **C/Fortran `OpenBLAS 0.3.31`+** (Jan 2026, BSD) is no longer a simple "safety vs. 5x speed" trade-off—it is a concrete engineering decision governed by **CPU architecture (x86-64 vs. ARM64)**, **thread-pool ownership (`rayon` vs. hidden OpenMP/pthreads)**, **Nix/Android/Wasm cross-build closure complexity**, and **maintainer bus factor**. On x86-64 (including Threadripper homelab nodes), `faer 0.24` ships runtime-dispatched AVX-512 and AVX2+FMA GEMM micro-kernels (`private-gemm-x86`) that stay within ~5% of OpenBLAS while eliminating C/Fortran FFI, `gfortran` Nix closures, and `fork()`/thread-pool contention ([Lib.rs — `faer`](https://lib.rs/crates/faer), [Reddit `r/rust` `faer` benchmarks](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)). However, an August 2026 `tenferro-rs` architectural audit revealed a critical nuance: **`faer 0.24` currently has no hand-tuned `aarch64` NEON GEMM kernels** (falling back to portable BLIS-style Rust loops on ARM64) and relies heavily on a single maintainer who moved development to Codeberg ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)). Meanwhile, `OpenBLAS 0.3.31`–`0.3.33` adds Lunar Lake, AmpereOne, Linux Apple M SoC auto-detection, `bfloat16`/`FP16` extensions, and fixes for `0.3.30` GEMM race conditions and post-`fork()` deadlocks ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [Phoronix `0.3.31`](https://www.phoronix.com/news/OpenBLAS-0.3.31)).

## Architecture, History & Ecosystem Evolution

1. **`OpenBLAS` (`0.3.30` Jun 2025 → `0.3.31` Jan 2026 → `0.3.33` Apr 2026)**:
   - Derived from GotoBLAS2 (BSD-3-Clause), combining hand-written architecture-specific assembly kernels with C/Fortran LAPACK wrappers ([OpenBLAS Project](http://www.openmathlib.org/OpenBLAS/)).
   - **`0.3.31` (Jan 15–16, 2026)** reverted a `0.3.30` matrix-partitioning optimization that caused GEMM race conditions and invalid numerical results, added `bfloat16` (`BGEMM`, `BGEMV`), `?GEMM_BATCH` / `?GEMM_BATCH_STRIDED`, FP16 (`SH` prefix) scaffolding, multithreaded `SLAED3`/`DLAED3` eigensolvers, post-`fork()` deadlock fixes, and CPU auto-detection for Intel Lunar Lake, AmpereOne, and Linux Apple M SoCs plus RISC-V CMake cross-compilation ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [Phoronix `0.3.31`](https://www.phoronix.com/news/OpenBLAS-0.3.31)).
   - Subsequent **`0.3.32`–`0.3.33` (Apr 2026)** releases fixed level-3 BLAS lock races (`GETRF` and concurrent level-3 calls), enabled automatic `BIGNUMA` above 256 cores, realigned with Reference-LAPACK 3.13, and added experimental Fil-C compilation support ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)).
2. **`faer` (`0.24.4`, Jun 24, 2026; JOSS `10.21105/joss.06099`, Jul 1, 2026)**:
   - Pure-Rust dense and sparse linear algebra (`MSRV 1.84`, ~96K SLoC, MIT, 812K monthly downloads, 728 dependent crates) ([Lib.rs — `faer`](https://lib.rs/crates/faer)).
   - Uses explicit caller-passed parallelism (`Par::Seq` / `Par::rayon(n)`) and stack-allocated scratchpad memory (`MemStack`) to avoid hidden global thread pools and steady-state heap allocations.
   - Development migrated to Codeberg with an unmonitored GitHub mirror; `private-gemm-x86` provides runtime-dispatched AVX2/AVX-512 on x86-64, while pre-0.22 NEON kernels were dropped ([`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
3. **Emerging Pure-Rust Siblings (`OxiBLAS` & `colmat`)**:
   - **`OxiBLAS` (SciRS2)** directly targets the ARM64 gap using `4x6` NEON micro-kernels, `PRFM` software prefetching, and `3M` complex GEMM (`88.95 Gflop/s` single-thread CGEMM; `130.8 Gflop/s` `f64` and `324.3 Gflop/s` `f32` parallel on Apple M3, self-reported at `100–118%` of OpenBLAS single-core GEMM) ([OxiBLAS Medium Benchmark](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)).
   - **`colmat` (`tensor4all`)** forks `faer` with nightly Reference-LAPACK 3.12 validation and explicit `threadteam` tokens so callers never hit global pool contention ([`openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md`](./openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md)).

## Technical & Nix Packaging Comparison

| Dimension                  | Pure-Rust `faer 0.24.4`                                          | `OpenBLAS 0.3.31`–`0.3.33`                                        | Engineering Implication                                                                       |
| :------------------------- | :--------------------------------------------------------------- | :---------------------------------------------------------------- | :-------------------------------------------------------------------------------------------- |
| Build & FFI toolchain      | Pure `cargo` (`MSRV 1.84`), zero C/Fortran                       | C compiler + `gfortran` (for full LAPACK) + `blas-src`/`bindgen`  | `faer` eliminates `libgfortran`, `openblas-src`, and CMake/Make cross-compile failures in Nix |
| Nix closure footprint      | Single Rust crate compiled into target binary                    | Adds `openblas` + `gfortran-unwrapped` runtime `.so` closure      | Pure-Rust cuts container/closure bloat and avoids `DYNAMIC_ARCH` vs. host-tuned rebuilds      |
| Thread-pool model          | Explicit `Par::rayon(n)` or `Par::Seq` per call                  | Internal pthreads/OpenMP global pool (`OPENBLAS_NUM_THREADS`)     | `faer` composes cleanly inside `tokio`/`rayon` servers without thread oversubscription        |
| x86-64 SIMD (Threadripper) | Runtime-dispatched AVX2+FMA / AVX-512 (`private-gemm-x86`)       | Hand-tuned Zen/AVX2/AVX-512 assembly kernels                      | Within ~5% on GEMM; `faer` wins big on full-pivoting LU & sparse LLT                          |
| ARM64 / Apple Silicon      | Portable BLIS-style Rust fallback (no hand-tuned NEON in `0.24`) | Hand-tuned ARM64/NEON, Apple M4/Linux M SoC, AmpereOne            | Evaluate `OxiBLAS` or host `Accelerate`/OpenBLAS if ARM64 GEMM dominates                      |
| `bfloat16` / `FP16` ML ops | Standard `f32`/`f64`/`c32`/`c64` focus                           | Native `BGEMM`/`BGEMV` (`bfloat16`) and `SH` (`FP16`) in `0.3.31` | OpenBLAS leads for low-precision CPU ML inference until pure-Rust `bf16` matures              |
| Maintenance & governance   | Single primary maintainer (Codeberg); unmonitored GitHub mirror  | Multi-maintainer `OpenMathLib` org; active point releases         | Isolate `faer` behind an internal trait boundary so backends stay swappable                   |

## Design Trade-Offs, Failure Modes & Benchmarks

- **Threadripper & High-Core-Count Scaling**: On multi-CCD Threadripper hosts running `rayon`-parallelized Rust services, OpenBLAS's default internal thread pool frequently collides with `rayon` worker threads, causing severe context-switching collapse unless `OPENBLAS_NUM_THREADS=1` is enforced globally (which then starves single-threaded large GEMMs). `faer`'s per-call `Par::rayon(n)` eliminates this impedance mismatch cleanly. Conversely, `OpenBLAS 0.3.32+` automatically enables `BIGNUMA` above 256 cores and exposes tuned NUMA-aware level-3 partitioning.
- **Historical Concurrency Bugs in C/Fortran BLAS**: `OpenBLAS 0.3.31` explicitly had to revert a `0.3.30` GEMM partitioning change that caused silent race-condition corruption, and `0.3.32` patched non-unified locks in concurrent level-3 BLAS and `GETRF` ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)). Pure-Rust `faer` prevents data races at compile time across shared buffers.
- **Matrix-Size Regimes**: Author and community benchmarks report `faer` is optimized for medium-to-large matrices (`> 20` elements); for tiny `2x2`–`4x4` graphics/physics transforms, `nalgebra` or `glam` remains faster ([Reddit `r/rust` `faer` 0.23](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)). On full-pivoting LU (`n = 1024..2048`), `faer`'s author reported `27 ms`–`281 ms` vs. OpenBLAS's `793 ms`–`8.99 s` ([Hacker News `faer-rs`](https://news.ycombinator.com/item?id=40143669)).
- **Bus-Factor & Replaceability Risk**: Because `faer` has one dominant maintainer and dropped ARM64 NEON kernels in `0.22`–`0.24`, tightly coupling application crates to `faer`-specific concrete types risks lock-in. Wrapping matrix ops behind a thin workspace trait allows swapping `faer` (x86-64/Wasm), `OxiBLAS` (ARM64), or `OpenBLAS`/`Accelerate` (heavy server `bf16`) per target.

## Cross-Platform, Wasm & Android Implications

- **WebAssembly (`wasm32-unknown-unknown` / WASI)**: `OpenBLAS` cannot practically target browser Wasm (Fortran/pthreads/assembly). `faer` compiles cleanly via `cargo build --target wasm32-unknown-unknown` with `Par::Seq` and optional `simd128`, enabling identical Rust math in browser `Launchpad` clients and server nodes.
- **Android (`aarch64-linux-android`, 16 KB ELF Alignment)**: Cross-compiling OpenBLAS + `gfortran` for Android NDK while maintaining mandatory Google Play `16 KB` `PT_LOAD` page alignment is fragile and bloats APK native libs. Pure-Rust `faer` (or `OxiBLAS` when NEON throughput matters) builds hermetically via `cargo-ndk` / Nix with zero `.so` packaging pain.
- **Nix Cross-Compilation & Binary Cache (`developing-today/code`)**: Pure-Rust `faer` builds cleanly inside Nix crane/naersk derivations without `gfortran`, `openblas` `DYNAMIC_ARCH` host-CPU leaks, or cross-sysroot linker flags, keeping Cloudflare Nix binary cache artifacts small and reproducible across Linux x86-64, Linux ARM64, and macOS.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Local Embeddings, Vector Scoring & Search)**: Default to **`faer 0.24`** behind a thin internal `LinearAlgebraBackend` trait for pure-Rust, zero-FFI cosine/PCA/clustering math across Linux, macOS, Android, and Wasm—avoiding `gfortran` closures and `rayon` oversubscription. Keep `glam`/`nalgebra` for tiny fixed-size geometry matrices.
- **Threadripper Homelab & `Fleet` Compute Workers**: Benchmark `faer 0.24` (`Par::rayon`) against `OpenBLAS 0.3.31+` on Threadripper x86-64 for any workload exceeding `1024x1024` dense GEMM or requiring `bfloat16` (`BGEMM`); use `OpenBLAS` only behind an opt-in Cargo feature flag (`--features openblas`) on dedicated x86-64/ARM64 Linux batch workers where `bf16` or >256-core `BIGNUMA` justifies the Nix closure cost.
- **`Roc` & `Launchpad`**: Pure-Rust `faer` (and `OxiBLAS` on ARM64) provides a clean static-link target for Roc native host extensions and Wasm-compiled `Launchpad` browser analytics without shipping external C/Fortran dynamic libraries.
- **`Super` (Multi-Tenant Control & Scoring Services)**: Explicit `Par::rayon` / `colmat`-style caller-owned thread pools prevent noisy-neighbor latency spikes when concurrent tenants trigger matrix ops inside an async Rust daemon.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - `OpenBLAS 0.3.31` (Jan 15–16, 2026) reverted a `0.3.30` GEMM partitioning race, added `bfloat16` (`BGEMM`/`BGEMV`), batched GEMM, FP16 scaffolding, post-`fork()` deadlock fixes, and Lunar Lake/AmpereOne/Linux Apple M SoC auto-detection ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [Phoronix](https://www.phoronix.com/news/OpenBLAS-0.3.31)).
  - `faer 0.24.4` (Jun 24, 2026, MIT, MSRV `1.84`, ~96K SLoC, 812K monthly downloads, JOSS `10.21105/joss.06099` Jul 1, 2026) is pure Rust with runtime-dispatched x86-64 AVX2/AVX-512 (`private-gemm-x86`), single primary maintainer on Codeberg, and no hand-tuned `aarch64` NEON GEMM kernels in `0.24` ([Lib.rs](https://lib.rs/crates/faer), [`tenferro-rs#1660`](https://github.com/tensor4all/tenferro-rs/issues/1660)).
- **Vendor / Community Benchmark Claims (Verify Locally)**:
  - Reported `faer` speedups (~21% faster than OpenBLAS on M1, within ~5% on x86, and 10–30x faster on full-pivoting LU) and `OxiBLAS`'s `100–118%` single-core M3 GEMM numbers are author- or community-reported ([Reddit `r/rust`](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/), [Hacker News](https://news.ycombinator.com/item?id=40143669), [OxiBLAS Medium](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)). Run targeted `criterion` benchmarks on the Threadripper host before locking in a default for large GEMM workloads.
- **Speculation**:
  - Whether `faer` re-introduces hand-tuned `aarch64` NEON kernels or `OxiBLAS`/`colmat` captures the ARM64 pure-Rust ecosystem in 2027 remains open; abstracting behind a workspace trait protects `developing-today/code` either way.

## Primary Citations

- [Lib.rs — `faer` (`0.24.4`, Jun 24, 2026, MIT)](https://lib.rs/crates/faer)
- [GitHub — `tensor4all/tenferro-rs#1660` CPU Linear Algebra Backend Audit (Aug 12, 2026)](https://github.com/tensor4all/tenferro-rs/issues/1660)
- [GitHub — `OpenMathLib/OpenBLAS` Releases (`0.3.31`–`0.3.33`)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [Phoronix — `OpenBLAS 0.3.31` Released (Jan 16, 2026)](https://www.phoronix.com/news/OpenBLAS-0.3.31)
- [OpenBLAS Project Homepage](http://www.openmathlib.org/OpenBLAS/)
- [Medium — How We Optimized Pure Rust (`OxiBLAS`) to Beat OpenBLAS on Apple Silicon (Dec 27, 2025)](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)
- [Reddit `r/rust` — `faer` 0.23 Release & M1/x86 Benchmarks (Sep 22, 2025)](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)
- [Hacker News — `Faer-rs` Linear Algebra Discussion & Full-Pivoting LU Timings](https://news.ycombinator.com/item?id=40143669)
