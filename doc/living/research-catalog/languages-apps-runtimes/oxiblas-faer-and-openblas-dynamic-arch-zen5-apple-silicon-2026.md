# Pure-Rust BLAS & Dynamic-Arch Dispatch (2026): OxiBLAS, faer & OpenBLAS 0.3.32–0.3.34 on Zen 5 & Apple Silicon

- **Slug**: `oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026`
- **Category**: Numerical Computing, SIMD Microkernels & Dynamic Dispatch
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [OxiBLAS vs. faer & OpenBLAS DYNAMIC_ARCH Benchmark for Nix Starter](./oxiblas-vs-faer-and-openblas-dynamic-arch-benchmark-for-nix-starter.md)
  - [faer 0.24.4 vs. OpenBLAS 0.3.33 Pure-Rust SIMD Linear Algebra (2026)](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [OpenBLAS 0.3.34, BLIS & Apple Accelerate SME BLAS (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **2026**, the trade-off between C/Fortran **OpenBLAS** (`DYNAMIC_ARCH`) and pure-Rust linear algebra (**`faer`** and newcomer **`OxiBLAS`**) sharpened around two practical failure modes: OpenBLAS's runtime CPU autodetection lag on new microarchitectures and compiler-specific AVX-512/SME miscompilations versus pure-Rust Cargo/Nix hermeticity. Upstream OpenBLAS releases (`0.3.29`–`0.3.34`) shipped critical fixes for GCC 15 AVX-512 small-matrix SGEMM miscompilations, LLVM Windows AVX-512 GEMM miscompilations, CMake SME runtime detection, Windows-on-Arm `DYNAMIC_ARCH`, and static-linking `DllMain` symbol collisions (`OpenBLASDllMain`) ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)), yet real-world 2026 benchmarks and bug reports still documented `DYNAMIC_ARCH` falling back to `Cooperlake` on AMD Zen 5 (Ubuntu `0.3.32`) and `armv8`/`vortex` instead of `vortexm4` on Apple M4 ([Eigen Zen 5 Benchmark Dec 2026](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/), [OpenBLAS Issue #5713](https://github.com/OpenMathLib/OpenBLAS/issues/5713)). Meanwhile, pure-Rust **`faer`** and **`OxiBLAS`** demonstrated competitive NEON/x86-64 microkernels with zero C toolchain dependencies ([faer Paper](https://github.com/sarah-quinones/faer-rs/blob/main/paper.md), [OxiBLAS Apple Silicon Write-Up](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)).

## 2. Library Comparison & 2026 Engineering Trade-Offs

| Dimension | OpenBLAS (`0.3.32`–`0.3.34`) | `faer` (`faer-rs`) | `OxiBLAS` (`cool-japan/oxiblas`) |
| --- | --- | --- | --- |
| **Language & Build** | C + Fortran + hand-tuned ASM; CMake/Make + `DYNAMIC_ARCH` | Pure Rust (`cargo add faer`); zero C/Fortran build deps | Pure Rust (`cargo add oxiblas`); zero C/Fortran build deps |
| **SIMD & Microkernels** | Broadest legacy + AVX-512 + Neoverse V2/V3 + Apple SME + `WASM128_GENERIC` ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)) | Explicit x86-64 & AArch64 NEON SIMD; SVE/SME/RVV planned as Rust intrinsics stabilize (or via JIT) ([faer Paper](https://github.com/sarah-quinones/faer-rs/blob/main/paper.md)) | 4×6 NEON register-tiled GEMM + `PRFM` prefetching + `beta=0` fast path + Gauss 3M complex GEMM ([OxiBLAS Write-Up](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)) |
| **Generics & API** | Fixed CBLAS/LAPACK `s/d/c/z` ABI | Generic over `f32`/`f64`/`c32`/`c64` + custom scalars (double-double, dual numbers); `MatRef`/`MatMut` views | BLAS-style API expanding into LAPACK decompositions |
| **2026 Pitfalls** | `DYNAMIC_ARCH` mis-detection (`Cooperlake` on Zen 5, `vortex` on M4); GCC 15 & LLVM Windows AVX-512 miscompilations; non-serialized concurrent parallel `SYRK` bug fixed mid-series | No native Apple SME/AMX yet; C/Python/Julia FFI still maturing | Early `0.1` maturity; LAPACK coverage still in progress; published M3 wins are **author-reported** |

## 3. Benchmarks, Failure Modes & Dynamic Linking Gotchas

- **OpenBLAS `DYNAMIC_ARCH` Dispatch Drift**:
  - In December 2026's Eigen Zen 5 benchmark, Ubuntu's packaged OpenBLAS `0.3.32` (`DYNAMIC_ARCH`, OpenMP) selected **`Cooperlake`** at runtime rather than a native Zen 5 kernel ([Eigen Zen 5 Benchmark](https://libeigen.gitlab.io/benchmarks/2026-09-zen5-blas-lapack/)).
  - On Apple Silicon, OpenBLAS `#5713` showed `0.3.32` falling back to generic **`armv8`** on both M3 and M4, and newer builds selecting `vortex` instead of **`vortexm4`** on M4 ([OpenBLAS #5713](https://github.com/OpenMathLib/OpenBLAS/issues/5713)).
- **Compiler & Static-Linking Traps**: OpenBLAS release notes document real-world **GCC 15.x** miscompilation of AVX-512 small-matrix `SGEMM`, **LLVM on Windows** AVX-512 `GEMM` miscompilation, a `CDOT`/`ZDOT` internal ABI mismatch in C-fallback LAPACK, and a Windows static-linking `DllMain` symbol conflict resolved by renaming it to **`OpenBLASDllMain`** ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)).
- **Author-Reported Pure-Rust `OxiBLAS` Apple M3 Numbers**: Moving from a 4×4 to a **4×6 NEON** microkernel with loop unrolling, `PRFM` software prefetching, and a `beta=0` fast path lifted single-core `f64` GEMM from **15 Gflop/s** to **~43 Gflop/s** (100%–118% of OpenBLAS's ~27 Gflop/s baseline on that M3 test), while Gauss 3M complex GEMM reached **88.95 Gflop/s** single-threaded and 2D blocked parallelism hit **130.8 Gflop/s (`f64`)** and **324.3 Gflop/s (`f32`)**, with GEMM-mapped `SYRK`/`SYR2K` achieving **12.5×** and **14.7×** over naive loops ([OxiBLAS Write-Up](https://kitasanio.medium.com/how-we-optimized-pure-rust-to-beat-openblas-on-apple-silicon-e70c1965fffb)). Treat these figures as **author-reported** until independently reproduced against OpenBLAS `0.3.34` with fixed `VORTEXM4`/SME dispatch and Apple Accelerate.

## 4. Cross-Platform, Wasm & Android Implications

- **Hermetic Cross-Compilation (Nix, Wasm, Android)**: Pure-Rust `faer` and `OxiBLAS` compile cleanly via `cargo` to Linux x86-64, ARM64 Android, macOS, and `wasm32` without Fortran compilers, CMake SME probes, or Windows `DllMain` symbol clashes.
- **When OpenBLAS Still Wins**: Workloads that require battle-tested full **Reference-LAPACK** coverage, legacy CBLAS ABI drop-in compatibility, or explicit Apple M4 SME / Neoverse V2/V3 `BGEMM`/`SBGEMM` hardware paths still favor OpenBLAS `>= 0.3.34` (or vendor BLAS like Apple Accelerate) when pinned to the right runtime target.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Nix)

- **Default to `faer` for Pure-Rust Services & Wasm**: For any Rust crate in `developing-today/code` needing dense linear algebra without C/Fortran Nix packaging pain, `faer` remains the most mature pure-Rust default, with `OxiBLAS` worth tracking as a high-speed BLAS-focused challenger.
- **Pin & Verify `OPENBLAS_CORETYPE` When Using OpenBLAS**: Whenever Nix or Ubuntu packages pull in OpenBLAS `DYNAMIC_ARCH` on Zen 5 (`amd-6` / Threadripper) or Apple Silicon nodes, explicitly verify the runtime-selected kernel target (and pin `>= 0.3.34`) so silent `Cooperlake` or `armv8` fallbacks do not throw away hardware throughput.

## 6. Verification & Epistemic Notes

- **Verified Facts**: OpenBLAS `0.3.29`–`0.3.34` fixes (CMake SME detection, Windows-on-Arm `DYNAMIC_ARCH`, LLVM Windows AVX-512 & GCC 15 AVX-512 small-matrix SGEMM workarounds, `WASM128_GENERIC`, concurrent parallel `SYRK` fix, `CDOT`/`ZDOT` ABI mismatch, `OpenBLASDllMain` rename), Ubuntu OpenBLAS `0.3.32` selecting `Cooperlake` on Zen 5 (Eigen Dec 2026 benchmark), Apple M3/M4 `DYNAMIC_ARCH` `armv8`/`vortex` issue (`#5713`), and `faer`'s generic scalar/SIMD architecture are verified directly from GitHub, GitLab, and official papers.
- **Author-Reported Benchmarks**: `OxiBLAS`'s Apple M3 Gflop/s and speedup figures (~43 / 88.95 / 130.8 / 324.3 Gflop/s, 100–118% of OpenBLAS, 12.5×/14.7× SYRK/SYR2K) are author-reported from `kitasanio.medium.com` and should be independently benchmarked against OpenBLAS `0.3.34` (`VORTEX`/`VORTEXM4`) and Accelerate before making production claims.
