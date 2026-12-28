# `colmat 0.36` & `threadteam-rs` (Dec 2026): Caller-Owned Thread Teams, LAPACK 3.12 Validation & OpenBLAS/MKL Trade-Offs vs. Upstream `faer`

> **Status**: Living Research Reference (`Lane 3 — Languages, Apps & Runtimes`)
> **Verified**: 2026-12-24
> **Primary Targets**: `id`, `fleet`, `super`, Nix hermetic Rust builds, performance engineering & runtime thread-pool isolation
> **Related Catalog Entries**:
>
> - [`faer 0.24.4` vs. OpenBLAS `0.3.33` (2025–2026): Pure-Rust SIMD Linear Algebra Microkernels & Hermetic Nix/Wasm Builds](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
> - [`oxiblas`, `faer`, and OpenBLAS Dynamic Arch on Zen 5 & Apple Silicon (2026)](./oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md)
> - [OpenBLAS `0.3.34` to `0.3.35` (2026): Zen 5, Apple M `SSYRK` & LLVM AVX-512 Refresh](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
> - [Google Highway `1.4.0` vs. Rust `pulp` and OpenBLAS for SIMD Kernels (Starter)](./google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter.md)
> - [Gungraun `0.18` to `0.19` (2025–2026): Deterministic Valgrind/Callgrind & Linux Perf CI Regression Gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)

## Executive Summary

[`colmat`](https://github.com/tensor4all/colmat-rs) (renamed from `t4a-faer` at `0.34.0` in November 2026 and at **`0.36.0`** on [docs.rs](https://docs.rs/colmat/latest/colmat/) as of December 2026) is an API-divergent scientific/HPC fork of Sarah Quinones's pure-Rust [`faer`](https://lib.rs/crates/faer) (`0.24.4`, MIT, MSRV `1.84`) maintained by the [`tensor4all` Rust stack](https://tensor4all.org/tensor4all-meta/stack/). Its defining architectural contribution is eliminating implicit global thread pools and hidden environment-variable thread controls: every parallel call takes a caller-owned [`threadteam-rs`](https://github.com/tensor4all/threadteam-rs) token (`Par::Team(t)` or `Par::Seq`) that can split recursively into nested sub-teams without oversubscribing host runtimes (Rayon, OpenMP, MPI, or Julia).

Alongside explicit thread ownership, `colmat` enforces three production numerical contracts that are directly relevant to our Rust performance engineering in `developing-today/code`:

1. **Nightly LAPACK 3.12 Conformance**: Decompositions (`?getrf`, `?geqp3`, `?gesvd`, `?syevd`, `?potrf`, Cholesky, LU, QR, SVD, eigendecomposition) are validated nightly against **LAPACK 3.12's own test suites**, with defects that also affect upstream crates preserved as standalone reproducers in `upstream-reports/` ([colmat-rs README](https://github.com/tensor4all/colmat-rs)).
2. **Zero Steady-State Allocation & Fixed-Thread Bitwise Reproducibility**: Steady-state calls are explicitly tested to allocate nothing, and results are bitwise reproducible at a fixed thread count ([tensor4all stack](https://tensor4all.org/tensor4all-meta/stack/)).
3. **Competitive Zen 5 Performance vs. Vendor BLAS (Author Claim)**: In the authors' published Zen 5 comparison (`tensor4all/colmat-benchmark`, using pinned CPU sets, an idle guard, and re-running discarded attempts rather than cherry-picking), `colmat` reports outperforming both Intel MKL and OpenBLAS in most measured cases ([tensor4all stack](https://tensor4all.org/tensor4all-meta/stack/); [colmat-rs README](https://github.com/tensor4all/colmat-rs)). Independent verification on ARM servers and other x86_64 generations remains an explicit open community request.

## 1. Architecture: Explicit Execution via `threadteam-rs` & Borrowed Views

Traditional C/Fortran BLAS stacks (OpenBLAS, MKL) and default Rayon-backed Rust crates rely on process-global thread pools or environment variables (`OPENBLAS_NUM_THREADS`, `OMP_NUM_THREADS`, `RAYON_NUM_THREADS`), causing nested-parallelism oversubscription when a host runtime calls into a linear algebra library.

The `tensor4all` stack ([stack architecture](https://tensor4all.org/tensor4all-meta/stack/)) solves this through three composable layers:

| Layer                             | Crate / Repo                                                   | Key Contract                                                                                                                                                                                                                                                                                                                                   |
| :-------------------------------- | :------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Thread Substrate**              | [`threadteam-rs`](https://github.com/tensor4all/threadteam-rs) | Provides scoped CPU thread-team placement tokens (`Pool`, `Exec`). Adds OpenMP-style teams with barriers, stable thread indices, and pinning on top of a **private Rayon pool**, allowing clean coexistence with standard Rayon, OpenMP, MPI, and Julia threads.                                                                               |
| **Dense & Sparse LA**             | [`colmat`](https://github.com/tensor4all/colmat-rs) (`0.36.0`) | Caller lends an idle team (`exec.team(\|t\| matmul(..., Par::Team(t)))`) or runs sequentially (`Par::Seq`). Teams split into sub-teams to arbitrary depth so a batch of small matrices executes 1 item/thread while a large factorization uses the entire team.                                                                                |
| **Strided Views & C/FFI Interop** | `strided-rs`, `tcontract`, `tlinalg`, `hdf5-rt`, `rsmpi-rt`    | Numerical kernels operate on borrowed strided views without owning allocations. `tcontract` speaks **TAPP** (community C interface for tensor products), while `hdf5-rt` and `rsmpi-rt` dynamically load HDF5/MPI at runtime (`dlopen`-style) so Rust extensions share host libraries with Julia or Python without duplicate-symbol conflicts. |

### Crate Features & Toolchain Notes

From the [`colmat` crate documentation](http://tensor4all.org/colmat-rs/):

- **`std`** _(default)_: Enables runtime CPU feature detection.
- **`rayon`** & **`threadteam`** _(default)_: `rayon` selects the `gemm` rayon backend; notably, `Par::Team` and `team::with_team` always rely on Rayon's iterator plumbing, so `rayon` is **not** an optional dependency for parallel execution.
- **`npy`**: Conversions to/from NumPy `.npy` matrix files.
- **`perf-warn`**: Emits performance warnings when operations are invoked with suboptimal memory layouts.
- **`nightly`**: Enables experimental SIMD (such as AVX-512) on nightly `rustc`.

## 2. Comparison: `colmat 0.36` vs. Upstream `faer 0.24.4` vs. OpenBLAS `0.3.32+`

| Dimension                  | `colmat 0.36` (`tensor4all`)                                                                                                   | Upstream `faer 0.24.4`                                                                                                                                                                      | OpenBLAS `0.3.32`–`0.3.35`                                                                                                                                                                       |
| :------------------------- | :----------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Implementation / Build** | Pure Rust (`gemm` + `pulp` heritage), hermetic Cargo/Nix builds                                                                | Pure Rust (MIT, MSRV `1.84`, ~96K SLoC, JOSS `doi:10.21105/joss.06099`) ([Lib.rs](https://lib.rs/crates/faer))                                                                              | C + assembly + optional Fortran (BSD-3-Clause); requires C/Fortran cross-toolchains and `DYNAMIC_ARCH` care ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases))              |
| **Thread Ownership**       | Caller-owned `threadteam` (`Par::Team` / `Par::Seq`); recursive sub-team splitting; zero global pool                           | Rayon global/scoped pool integration                                                                                                                                                        | Global thread pool / OpenMP / pthreads; env-var tuning (`NO_AFFINITY=1` default on Linux)                                                                                                        |
| **Correctness Oracle**     | Nightly **LAPACK 3.12** test suites; upstream bug reproducers in `upstream-reports/`                                           | Upstream test suite + community bug reports                                                                                                                                                 | Reference-LAPACK integration + CBLAS/utests; recent 0.3.32 fixed GCC 15 ARM64 DDOT & AVX-512 small-SGEMM miscompilations ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)) |
| **API Stability**          | Explicitly **not** API-compatible with upstream `faer`; semver breaking changes allowed (`0.33` `t4a-faer` → `0.34+` `colmat`) | Stable downstream ecosystem (728 dependent crates on Lib.rs)                                                                                                                                | Stable CBLAS / Fortran BLAS / LAPACK ABI                                                                                                                                                         |
| **Wasm / Embedded Fit**    | Pure Rust (`no_std` caveats due to `rayon` for `Par::Team`; `Par::Seq` for single-threaded)                                    | Pure Rust, strong hermetic Nix/Wasm story (see [faer vs. OpenBLAS](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)) | Preliminary `WASM128_GENERIC` target moved to dedicated `WASM` arch in `0.3.32`                                                                                                                  |

## 3. Verified Trade-Offs, Failure Modes & Open Gaps

- **API Divergence Lock-In**: Adopting `colmat` means opting out of upstream `faer`'s 728-crate ecosystem (such as `faer-ext 0.8.0`) because `colmat` intentionally breaks API compatibility where caller-owned teams require different signatures ([t4a-faer archive note](https://github.com/tensor4all/t4a-faer)).
- **`with_team(N)` Pool-Sizing Caveat (`#73`)**: The convenience wrapper `colmat::team::with_team(N, |par| ...)` is intended only for one-off calls; each invocation builds/acquires a pool, and the underlying pool currently allocates `N` worker threads of which the team uses `N - 1` while one thread stays parked ([colmat-rs README](https://github.com/tensor4all/colmat-rs)). Production callers must construct and reuse a `threadteam::Pool` explicitly.
- **Thread-Width Heuristic Still Evolving (`#280`)**: Currently each parallel region runs at the widest width that pays for its dispatch cost rather than dynamically selecting the fastest width; optimal width/placement tuning under `threadteam` remains an active open work item.
- **Unsuitable for Low-Dimensional Game/UI Math**: Both `faer` and `colmat` explicitly caution that their strided medium/large-matrix design is ill-suited for 2D/3D graphics or game physics vectors, where `nalgebra` or `glam` remain superior ([colmat docs](http://tensor4all.org/colmat-rs/)).
- **Platform Benchmark Coverage**: Published Zen 5 charts are author-reported; ARM64 server (Neoverse/Apple Silicon) and non-Zen-5 Intel numbers still need independent reproduction under the `colmat-benchmark` protocol.

## 4. Concrete Relevance to `developing-today/code`

1. **Adopt `threadteam`-Style Explicit Execution Tokens in `id` & `fleet` Compute Crates**: Even outside linear algebra, `threadteam-rs`'s core rule—_no library starts a hidden global thread pool or reads thread counts from environment variables; callers pass an owned execution token_—is a high-leverage pattern for `id` daemons, `fleet` workers, and embedded Android/JNI libraries where competing Tokio/Rayon pools cause tail-latency spikes.
2. **Prefer Pure-Rust `faer` (Ecosystem) or `colmat` (Strict Thread Isolation + LAPACK 3.12) Over `openblas-src` in Hermetic Nix & Cross-Compilation Pipelines**: OpenBLAS `0.3.32` release notes highlight recurring compiler/ABI hazards (GCC 15 miscompilations on ARM64 DDOT and AVX-512 small SGEMM, Windows static-link `DllMain` collisions renamed to `OpenBLASDllMain`, MinGW `gfortran` JVM startup deadlocks). Pure-Rust linear algebra eliminates Fortran toolchains and C ABI drift in our Nix flakes and Cloudflare/Android builds.
3. **Runtime `dlopen` Pattern (`hdf5-rt` / `rsmpi-rt`) for Optional Native Plugins**: The `tensor4all` pattern of loading shared C libraries at runtime to share a host process's existing library instance without link-time symbol collisions is directly applicable when `id` or Roc native hosts integrate optional system libraries on Linux/macOS/Android.
4. **Benchmark Hygiene Protocol**: Adopting `colmat-benchmark`'s discipline (pinned CPU sets, idle guard, re-running discarded noisy attempts rather than picking minimum/cherry-picked runs) complements our deterministic [Gungraun CI gates](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md).

## 5. Verification & Sources

- [GitHub — `tensor4all/colmat-rs` (Derived from `faer`, Renamed from `t4a-faer` at `0.34.0`)](https://github.com/tensor4all/colmat-rs)
- [docs.rs — `colmat 0.36.0` API Documentation](https://docs.rs/colmat/latest/colmat/)
- [tensor4all — Rust Stack Architecture & Zen 5 / LAPACK 3.12 Overview (Dec 2026)](https://tensor4all.org/tensor4all-meta/stack/)
- [GitHub — `tensor4all/threadteam-rs` (Scoped CPU Thread-Team Placement Token)](https://github.com/tensor4all/threadteam-rs)
- [GitHub — `tensor4all/t4a-faer` (Archived Pre-Rename Repository, Nov 12, 2026)](https://github.com/tensor4all/t4a-faer)
- [Lib.rs — `faer 0.24.4` Crate Metadata & MSRV](https://lib.rs/crates/faer)
- [GitHub — `OpenMathLib/OpenBLAS` Releases (`0.3.32`–`0.3.33`)](https://github.com/OpenMathLib/OpenBLAS/releases)
