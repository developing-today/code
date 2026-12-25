# OpenBLAS `0.3.33`–`0.3.34` (Jul 2026) & `0.3.35` Queue Refresh: Concurrency, Fil-C, Zen 4/5 & Windows LLVM AVX-512

- **Slug**: `openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: OpenBLAS 0.3.34/0.3.35 Zen 4/5 & Apple M Nix CI Audit](./openblas-0335-zen5-and-apple-m-nix-ci-audit-starter.md)
  - [OpenBLAS 0.3.34 (July 2026), BLIS & Apple Accelerate ARM SME/AMX Landscape (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
  - [OpenBLAS 0.3.30 to 0.3.33 (2025-2026): WASM128, Apple M4 SME, Dynamic Arch & Fork GEMM Fixes](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
  - [faer 0.24.4 vs. OpenBLAS 0.3.33: Pure-Rust SIMD Microkernels & Nix/Wasm](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)

## Executive Summary

Building on our earlier `lane3-b052` comparison against BLIS and Apple Accelerate, a full audit of the **OpenBLAS `0.3.33` (Apr 23, 2026)** and **`0.3.34` (Jul 16, 2026, commit `e016600`)** release notes ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases)) plus downstream late-2026 packaging reports surfaces six operational fixes and one active Zen 4/5 regression that directly affect Nix, macOS, Windows, and Android builds:

1. **Level-3 Concurrency & macOS Clang C11 Race Fixes (`0.3.34`)**: Fixed race conditions between concurrent calls to Level-3 BLAS routines caused by inadvertent non-unified locks, fixed a `GETRF` race condition, and fixed Clang on macOS misdetecting C11 atomic capability (which had silently re-introduced concurrent call races).
2. **Known `0.3.34` Regression on AMD Zen 4/5 (`OpenBLAS#6013`, Fixed for `0.3.35`)**: Downstream scientific packaging (`GEMMA`) documents a crash in OpenBLAS `0.3.34` on **AMD Zen 4/5** when `OPENBLAS_CORETYPE` is used, tracked as `OpenMathLib/OpenBLAS#6013` and fixed on `develop` for `0.3.35` ([GEMMA INSTALL.md](https://github.com/genetics-statistics/GEMMA/blob/master/INSTALL.md)).
3. **ARM64 & Apple Silicon (`0.3.34`)**: Added optimized `OMATCOPY_CT` and `OMATCOPY_RT` kernels across all ARM64 targets, fixed `SDOT`/`DDOT` uninitialized results on non-SVE CPUs, fixed Apple M `CGETF2`/`ZGETF2` LLVM miscompilation and multi-core `SSYRK` miscalculations (on systems larger than the Mac mini), fixed **Apple M CPU time miscalculation** that made internal benchmarks report **40x too slow**, fixed CMake `DYNAMIC_ARCH` SME runtime detection, and restored the Windows-on-Arm `DYNAMIC_ARCH` fix inadvertently dropped in `0.3.33`.
4. **x86-64, Windows LLVM AVX-512 & BIGNUMA (`0.3.33`–`0.3.34`)**: `0.3.33` added a workaround for **LLVM miscompiling AVX-512 GEMM kernels on Windows** and made **`BIGNUMA` automatic above 256 CPU cores** ([Phoronix](https://www.phoronix.com/news/OpenBLAS-0.3.33-Released)). `0.3.34` fixed wrong `TRSM` results on AMD Barcelona / 32-bit Ryzen builds, added autodetection for QEMU's fake Opteron CPUID on AMD hosts, and fixed GCC 15/16 32-bit FreeBSD miscompilations.
5. **New Extensions, Reference-LAPACK 3.13 Alignment & Fil-C (`0.3.34`)**: Added an extension to override the default `XERBLA` error handler, reimplemented `GEADD` with independent transposition of both matrices, added experimental compilation support for the **Fil-C** memory-safe LLVM C toolchain, and imported 30+ Reference-LAPACK 3.13 fixes (including `DGEJSV` workspace corruption PR 1270, `LAPACKE_?lacpy_work` row-major corruption PR 1318, and `?BDSDC` QR switch PR 1300).

## Architecture & Evolution

### Threading, `BIGNUMA`, and `XERBLA` Extensibility

- **Automatic `BIGNUMA` (`> 256` cores)**: Previously required manual `BIGNUMA=1` at compile time (supporting up to 1024 cores / 128 NUMA nodes on Linux `x86_64`); `0.3.33` enables it automatically when core count exceeds 256, preventing startup buffer failures on high-core EPYC/Xeon hosts ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [Phoronix](https://www.phoronix.com/news/OpenBLAS-0.3.33-Released), [IBM OpenBLAS 0.3.34 metadata](https://wheels.developerfirst.ibm.com/ppc64le/linux-v2026.09.0/openblas/0.3.34)).
- **Multithreading Thresholds**: `0.3.34` expanded small-problem threading cutoffs across `SPR`/`SPR2`/`SYR`/`SYR2`/`TBMV`/`TPMV`, `GETRS`, `LAED3`, `LASWP`, `LAUUM`, `TRTRS`, and `ZTRTRI`, reducing thread-pool wake overhead on small matrices.
- **Overridable `XERBLA`**: Crucial for Rust/Zig FFI callers—historically, Fortran/C `XERBLA` could `exit()` or write directly to `stdout`/`stderr` on invalid arguments; `0.3.34`'s override hook lets host runtimes trap BLAS parameter errors cleanly instead of aborting the process.

### Packaging & Platform Caveats (Android, Windows, Nix)

- **vcpkg Android SME Patch**: `vcpkg`'s `openblas 0.3.34` port still carries `android-exclude-sme.diff` and `arm64-generic-omatcopy.diff` alongside a `simplethread` feature toggle ([vcpkg OpenBLAS](https://vcpkg.io/en/package/openblas.html)), showing that Android NDK cross-builds must explicitly exclude ARMv9 SME kernels when targeting generic ARM64 devices.
- **OpenMP vs. Pthreads Env Precedence**: When built with `USE_OPENMP=1`, OpenBLAS **ignores** `OPENBLAS_NUM_THREADS` and `GOTO_NUM_THREADS` and obeys only `OMP_NUM_THREADS`; in pthreads builds, precedence is `OPENBLAS_NUM_THREADS > GOTO_NUM_THREADS > OMP_NUM_THREADS` ([IBM OpenBLAS 0.3.34 metadata](https://wheels.developerfirst.ibm.com/ppc64le/linux-v2026.09.0/openblas/0.3.34)).
- **RISC-V & Wasm**: `0.3.34` fixed `ZVL256` `SGEMM`/`DGEMM` regressions from `0.3.33`, added `ZVL128B`/`ZVL256B` `TRSM` kernels and a dedicated SiFive U74 target, while `0.3.33` added optimized `STRSM`/`DTRSM` kernels for `WASM128_GENERIC`.

## Design Trade-Offs & Failure Modes

| Failure Mode                                        | Affected Version / Target     | Mitigation                                                                                             |
| --------------------------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------ |
| `OPENBLAS_CORETYPE` crash on AMD Zen 4/5 (`#6013`)  | `0.3.34` on Zen 4/5           | Avoid forcing `OPENBLAS_CORETYPE` on `0.3.34`, cherry-pick `#6013`, or upgrade to `0.3.35` when tagged |
| Concurrent Level-3 BLAS / Clang macOS C11 races     | `< 0.3.34`                    | Upgrade to `>= 0.3.34`; never pin `0.3.32`/`0.3.33` for multi-threaded Rust/macOS services             |
| Windows LLVM AVX-512 GEMM miscompilation            | `< 0.3.33` on Win x86-64 LLVM | Floor at `>= 0.3.33` (`0.3.34` recommended)                                                            |
| Android ARM64 SME illegal instruction / build break | `0.3.34` Android cross-builds | Disable SME (`NO_SME` / `android-exclude-sme.diff`) for generic Android NDK targets                    |
| Pure-Rust / Wasm hermetic build complexity          | All OpenBLAS versions         | Prefer `faer` (pure Rust) for `id`/`Fleet`/Wasm unless LAPACK 3.13 compatibility is mandatory          |

## Relevance to `developing-today/code` (`id`, `Fleet`, Nix, Homelab)

- **Homelab Threadripper / Zen 4–5 & Nix**: Do not set `OPENBLAS_CORETYPE` on `0.3.34` without patching `#6013`; verify Nixpkgs' OpenBLAS revision before bumping.
- **macOS Apple Silicon & Windows CI**: Floor any OpenBLAS dependency at **`>= 0.3.34`** to capture the macOS Clang C11 concurrency fix, Apple M `SSYRK`/`CGETF2` fixes, Windows-on-Arm `DYNAMIC_ARCH` restoration, and Windows LLVM AVX-512 workaround.
- **Safe FFI Integration**: Register `0.3.34`'s custom `XERBLA` handler in any Rust/Zig CBLAS wrapper so invalid dimensions return typed errors instead of crashing the host process.

## Epistemic Classification

- **Verified Facts**: All `0.3.33` (Apr 23, 2026) and `0.3.34` (Jul 16, 2026) release notes directly verified from [OpenMathLib/OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), `BIGNUMA` auto-detection from [Phoronix](https://www.phoronix.com/news/OpenBLAS-0.3.33-Released), `vcpkg` port patches from [vcpkg.io](https://vcpkg.io/en/package/openblas.html), and `OpenBLAS#6013` Zen 4/5 `OPENBLAS_CORETYPE` bug reference from [GEMMA INSTALL.md](https://github.com/genetics-statistics/GEMMA/blob/master/INSTALL.md).
- **Vendor / Maintainer Claims**: Fil-C compatibility is explicitly labeled "experimental" by OpenBLAS maintainers.
- **Speculation / Open Questions**: Exact release date for OpenBLAS `0.3.35` (not yet tagged on GitHub Releases as of Dec 24, 2026).

## Primary Citations

- [Releases · OpenMathLib/OpenBLAS (`v0.3.34`, `v0.3.33`, `v0.3.32`) — GitHub](https://github.com/OpenMathLib/OpenBLAS/releases)
- [OpenBLAS 0.3.33 Released With Automatic "BIGNUMA" For More Than 256 CPU Cores — Phoronix](https://www.phoronix.com/news/OpenBLAS-0.3.33-Released)
- [GEMMA INSTALL.md (`OpenMathLib/OpenBLAS#6013` Zen 4/5 `OPENBLAS_CORETYPE` note) — GitHub](https://github.com/genetics-statistics/GEMMA/blob/master/INSTALL.md)
- [openblas `0.3.34` Port & Patches — vcpkg.io](https://vcpkg.io/en/package/openblas.html)
- [OpenBLAS `0.3.34` Package Metadata & Threading Docs — IBM DeveloperFirst](https://wheels.developerfirst.ibm.com/ppc64le/linux-v2026.09.0/openblas/0.3.34)
- [OpenBLAS — Wikipedia](https://en.wikipedia.org/wiki/OpenBLAS)
