# OpenBLAS, BLAS/LAPACK C/Fortran ABI Boundaries & Pure-Rust Linear Algebra (`faer`)

- **Status:** `Researched (Deep)`
- **Category:** `software-tool`
- **Lane:** `lane3-languages-apps-runtimes`
- **Tracking Issue(s):** `#20785` (Research Epic)
- **Related Entries:** [`blis-flame-gemm-microkernel-framework.md`](blis-flame-gemm-microkernel-framework.md), [`rust-faer-pure-rust-linear-algebra.md`](rust-faer-pure-rust-linear-algebra.md), [`zig-build-system-cross-compilation-c-abi.md`](zig-build-system-cross-compilation-c-abi.md), [`android-ndk-elf-16kb-page-alignment.md`](../topics-concepts/android-ndk-elf-16kb-page-alignment.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Researched:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Basic Linear Algebra Subprograms (BLAS) and LAPACK form the computational floor beneath scientific computing, ML inference, signal processing, and physics/graphics solvers. In practice, adopting a native BLAS/LAPACK stack such as **OpenBLAS** introduces non-trivial dynamic-linking, ABI, integer-width, and thread-pool boundary hazards when embedded inside Rust, Zig, or Roc hosts—especially across heterogeneous targets (Linux servers, macOS Apple Silicon, Android, and WebAssembly). This article audits OpenBLAS's architecture and ABI surface alongside **BLIS**, **Apple Accelerate**, **NVPL BLAS**, and pure-Rust **`faer`** (`faer-rs`).

## 2. Architecture, History & Evolution

- **GotoBLAS2 -> OpenBLAS lineage (Verified):** OpenBLAS was forked from the BSD-licensed **GotoBLAS2 1.13** after Kazushige Goto left TACC, continuing under Zhang Xianyi and Martin Kroeker and moving under the `OpenMathLib` GitHub organization in summer 2023. As of April 23, 2026, the current release is **OpenBLAS 0.3.33** (BSD license) ([OpenBLAS Home](http://www.openmathlib.org/OpenBLAS/)).
- **Microkernel & Dynamic Dispatch (Verified):** OpenBLAS achieves near-peak Level-3 GEMM throughput via hand-tuned assembly/intrinsic kernels blocked for L1/L2/L3 caches across x86-64 (AVX, AVX2, AVX-512), Arm (NEON, SVE/SME), POWER, RISC-V, and LoongArch. Distribution builds typically compile with `DYNAMIC_ARCH=1` so a single shared library detects CPU features at startup and selects the matching kernel; runtime selection can be overridden via `OPENBLAS_CORETYPE` (e.g., `Haswell`) and inspected via `openblas_get_corename()` and `openblas_get_config()` ([OpenBLAS FAQ](https://www.openmathlib.org/OpenBLAS/docs/faq/)).
- **Layered Alternatives (Verified):**
  - **BLIS (`flame/blis`)** refactors the GotoBLAS algorithm into a portable C loop nest over a much smaller architecture-specific microkernel, supporting generalized row/column strides and the `1m` method for complex Level-3 BLAS without separate complex assembly kernels ([BLIS GitHub](https://github.com/flame/blis), [SC13 BLIS Paper](https://www.cs.utexas.edu/~flame/pubs/sc13.pdf)).
  - **Pure-Rust `faer`** (`sarah-quinones/faer-rs`) implements dense and sparse linear algebra from scratch in Rust on top of `pulp` (safe runtime SIMD dispatch for AVX2/AVX-512/NEON/Wasm32 SIMD and experimental Apple AMX), eliminating C/Fortran linker and symbol-versioning boundaries ([faer-rs](https://github.com/sarah-quinones/faer-rs), [pulp](https://github.com/sarah-quinones/pulp)).

## 3. Design Trade-offs & ABI Boundaries

| Dimension          | OpenBLAS (C/Fortran `.so`/`.a`)                                                             | BLIS (`libblis`)                                                       | Apple Accelerate / NVPL BLAS                                          | Rust `faer` (`faer-rs`)                                               |
| ------------------ | ------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------- |
| **ABI / Linking**  | CBLAS + Fortran 77 ABI; `DYNAMIC_ARCH` adds `gotoblas` symbol                               | C native API + CBLAS/BLAS compat layer                                 | Vendor-managed OS/SDK `.dylib`/`.so` (interface + core split in NVPL) | Pure Rust crate; zero C/Fortran FFI                                   |
| **Integer Width**  | LP64 (32-bit `int`) default; ILP64 via `INTERFACE64=1` (`USE64BITINT`) + `SYMBOLSUFFIX=64_` | Configurable LP64/ILP64                                                | Explicit LP64 vs. ILP64 interface libs (e.g. `libnvpl_blas_ilp64_*`)  | Rust `usize` indexing natively                                        |
| **Threading**      | Internal pthreads or OpenMP; conflicts with outer Rayon/Tokio pools                         | Control-tree multithreading (OpenMP, pthreads, HPX) + per-call control | GCD (Accelerate) or `seq`/`gomp` interface selection (NVPL)           | Integrates directly with Rayon (`Par::rayon(...)`) or single-threaded |
| **Wasm / Android** | Heavy cross-compile; Android 16 KB ELF alignment required on `.so`                          | Smaller microkernel surface; still C cross-compile                     | Platform-locked (Apple / NVIDIA Arm)                                  | Compiles to `wasm32` SIMD and Android via standard `cargo` + `no_std` |

## 4. Failure Modes & Production Hazards

1. **Thread-Pool Oversubscription (Verified):** Calling multithreaded OpenBLAS from inside an already-parallel Rust (`rayon`), Tokio blocking pool, or Python multiprocessing worker spawns `N_workers * N_cores` threads, causing severe context-switching thrashing (e.g., 4 workers x 8 threads = 32 threads on 8 cores). OpenBLAS explicitly instructs setting `OPENBLAS_NUM_THREADS=1`, calling `openblas_set_num_threads(1)`, or compiling single-threaded with `USE_THREAD=0 USE_LOCKING=1` (with `USE_LOCKING=1` critical for thread safety when invoked concurrently from user threads) ([OpenBLAS FAQ](https://www.openmathlib.org/OpenBLAS/docs/faq/)).
2. **Thread Affinity Pinning Collisions (Verified):** OpenBLAS can pin worker threads by default, starving sibling async executors or audio/render threads; disable via `OPENBLAS_MAIN_FREE=1` (or build-time `NO_AFFINITY=1`).
3. **LP64 vs. ILP64 Silent ABI Corruption (Verified):** Linking an LP64 (32-bit integer) caller against an ILP64 (64-bit integer) BLAS library—or loading both into the same process without symbol suffixing (`SYMBOLSUFFIX=64_` in OpenBLAS, `blas-symbol-suffix` in NumPy)—causes silent wrong results or segfaults ([NVPL BLAS Docs](https://docs.nvidia.com/nvpl/25.1.1/blas/programming_model/building_and_linking.html), [NumPy BLAS/LAPACK Docs](https://numpy.org/doc/2.5/building/blas_lapack.html), [OpenBLAS #646](https://github.com/OpenMathLib/OpenBLAS/issues/646)).
4. **Fortran Complex Return-Value ABI Trap (Verified):** OpenBLAS defaults to the F2C convention of returning complex scalars (e.g., `cdotu`) on the stack rather than via a hidden first pointer argument (`gfortran` default on some platforms). OpenBLAS recommends calling the **CBLAS** interface rather than raw Fortran symbols ([OpenBLAS FAQ](https://www.openmathlib.org/OpenBLAS/docs/faq/)).
5. **Dynamic-Arch Symbol Drift & Virtualized CPUID (Verified):** Upgrading between `DYNAMIC_ARCH=1` and fixed-target builds can fail at load time with `undefined symbol: gotoblas`. On Xen/KVM guests, masked AVX-512 CPUID bits cause silent fallback to AVX2 or `SIGILL` unless hypervisor flags match the build target.

## 5. Benchmarks, Performance & Current State

- **Verified vs. Community-Reported Numbers:**
  - _Community benchmarks (reported by `faer` author & users, non-standardized hardware):_ On x86-64 desktop workloads, `faer` typically tracks within ~5% of OpenBLAS (and trails proprietary Intel MKL on Intel CPUs); on Apple M1, `faer` was reported ~21% faster than OpenBLAS, while Apple Accelerate (using hardware AMX) was >2x faster than default `faer` and ~23% faster than `faer`'s experimental AMX path ([r/rust faer 0.23](https://www.reddit.com/r/rust/comments/1nnrovi/faer_efficient_linear_algebra_library_for_rust/)).
  - _Full-pivoting LU factorization (author benchmark, `n=1024` / `n=1536`):_ `faer` reported 27.06 ms / 73.57 ms vs. MKL 186.33 ms / 605.71 ms and OpenBLAS 793.26 ms / 2.65 s due to blocked/parallelized pivoting strategies ([HN faer-rs thread](https://news.ycombinator.com/item?id=40143669)).
  - _Small-matrix caveat (Verified):_ Both OpenBLAS and `faer` optimize for medium/large matrices (>20x20); for small fixed-size 2D/3D transforms (games/UI), `nalgebra` or `glam` remain superior.
- **Pluggable Runtime Dispatch:** Ecosystems like NumPy (`blas-order`: MKL, Accelerate, OpenBLAS, FlexiBLAS, BLIS) and Nixpkgs (`blas`/`lapack` provider overrides) decouple build-time interfaces from runtime implementations ([NumPy BLAS/LAPACK Docs](https://numpy.org/doc/2.5/building/blas_lapack.html)).

## 6. Cross-Platform, Wasm & Android Implications

- **WebAssembly / Cloudflare Workers:** OpenBLAS requires Emscripten/WASI C compilation and lacks native `wasm32` assembly microkernels; pure-Rust `faer` + `pulp` compiles cleanly to `wasm32` with `simd128` and `no_std` support, avoiding FFI glue.
- **Android (API 24+ / Android 15+ 16 KB Pages):** Bundling `libopenblas.so` in an APK/AAB requires NDK r28+ (or `-Wl,-z,max-page-size=16384`) to satisfy Google Play's 16 KB ELF LOAD alignment mandate, plus careful `OPENBLAS_NUM_THREADS` clamping on big.LITTLE SoCs where offline cores can distort startup thread counts.
- **Nix & Reproducible CI:** In Nix, pinning OpenBLAS with `DYNAMIC_ARCH=1` avoids impure `-march=native` binary-cache breakage across heterogeneous builder/runner CPUs, whereas pure-Rust `faer` achieves runtime SIMD dispatch via `pulp` inside a single reproducible binary.

## 7. Concrete Relevance to `developing-today/code`

- **`id` & Roc Hosts:** Avoid linking C/Fortran OpenBLAS into `id` or Roc platform hosts unless an explicit dense-LAPACK workload demands it; default to pure-Rust `faer` (for medium/large matrices) or `glam`/`nalgebra` (for small math) so `id` keeps a single static Rust binary, clean Nix caching, and zero Rayon/Tokio thread oversubscription.
- **Launchpad / Fleet / Cloudflare Nix Cache:** Where Python/C++ numeric tools in the workspace do pull OpenBLAS via Nix, standardize on `OPENBLAS_NUM_THREADS=1` + `OPENBLAS_MAIN_FREE=1` in multi-worker environments and enforce `DYNAMIC_ARCH=1` for shared binary cache portability.
- **Android Targets:** Any native `.so` shipping BLAS or Rust linear algebra must pass 16 KB ELF alignment verification before Play Store submission (see [`android-ndk-elf-16kb-page-alignment.md`](../topics-concepts/android-ndk-elf-16kb-page-alignment.md)).

## 8. Primary Citations & Links

- [OpenBLAS Official Site (v0.3.33, Apr 2026)](http://www.openmathlib.org/OpenBLAS/)
- [OpenBLAS FAQ (Threading, `DYNAMIC_ARCH`, F2C ABI)](https://www.openmathlib.org/OpenBLAS/docs/faq/)
- [OpenBLAS Issue #646 — Standardize ILP64 SONAME and Symbol Suffix](https://github.com/OpenMathLib/OpenBLAS/issues/646)
- [OpenBLAS Issue #2717 — `INTERFACE64=1` / `USE64BITINT` / `SYMBOLSUFFIX`](https://github.com/OpenMathLib/OpenBLAS/issues/2717)
- [NumPy v2.5 Manual — BLAS and LAPACK Build & ILP64 Selection](https://numpy.org/doc/2.5/building/blas_lapack.html)
- [NVIDIA NVPL BLAS — LP64/ILP64 & Threading Interface Split](https://docs.nvidia.com/nvpl/25.1.1/blas/programming_model/building_and_linking.html)
- [BLIS (`flame/blis`) Framework Repository](https://github.com/flame/blis) & [SC13 BLIS Portability Paper](https://www.cs.utexas.edu/~flame/pubs/sc13.pdf)
- [`faer-rs` Pure-Rust Linear Algebra](https://github.com/sarah-quinones/faer-rs) & [`pulp` Runtime SIMD Dispatch](https://github.com/sarah-quinones/pulp)
