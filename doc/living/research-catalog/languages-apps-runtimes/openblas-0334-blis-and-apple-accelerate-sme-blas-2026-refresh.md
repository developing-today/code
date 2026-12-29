# OpenBLAS 0.3.34 (July 2026), BLIS & Apple Accelerate ARM SME/AMX Landscape (2026 Refresh)

- **Slug**: `openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [OpenBLAS 0.3.30 to 0.3.33 (2025-2026): WASM128, Apple M4 SME, Dynamic Arch & Fork GEMM Fixes](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md)
  - [faer 0.24.4 vs. OpenBLAS 0.3.33: Pure-Rust SIMD Microkernels & Nix/Wasm](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)
  - [Starter: OpenBLAS 0.3.34 vs. BLIS & Apple Accelerate SME for macOS/Nix Builds](./openblas-0334-vs-blis-and-apple-accelerate-sme-for-macos-nix-builds.md)

## Executive Summary

By late 2026, choosing a BLAS backend across **macOS Apple Silicon (M4+ SME)**, **Linux `x86_64` (AVX-512 / AMX)**, **Windows-on-Arm**, and **hermetic Nix/Wasm builds** settled into clear capability tiers:

1. **OpenBLAS `0.3.34` (July 16, 2026)** ([OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases), [Changelog.txt](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)): Hardens Apple M, x86-64, Windows, and WebAssembly targets — fixing LLVM `CGETF2`/`ZGETF2` miscompilations and multi-core `SSYRK` bugs on Apple M machines larger than the Mac mini, GCC 15 AVX-512 small-SGEMM miscompilations, non-serialized parallel `SYRK` races, `VORTEXM4`/`ARMV9SME` single-threaded builds, Windows static-link `DllMain` collisions (`OpenBLASDllMain`), and dedicated `WASM128_GENERIC` builds.
2. **BLIS (`flame/blis`, BSD-3-Clause)**: Remains cleanly engineered for custom microkernel research, **but still ships no released general-purpose ARM SME/SME2 or Intel AMX configuration** as of November 2026 (only experimental PR `flame/blis#921`), causing both the **RIKEN Fugaku-NEXT Technical Report (May 2026)** and **IPDPS 2026 ARM SME GEMM** benchmarks to exclude BLIS for SME workloads ([Arm SME Insights](https://learn.arm.com/insights/sme/), [RIKEN Fugaku-NEXT Report](https://www.r-ccs.riken.jp/fugaku-next/fugakunext_basicdesign-technicalreport_en.pdf), [IPDPS 2026](https://www.computer.org/csdl/proceedings-article/ipdps/2026/060200b233/2hJUChWuiaY)).
3. **Apple Accelerate (macOS/iOS)**: Continues to lead raw matrix-multiply throughput on Apple Silicon via first-party AMX/SME dispatch (confirmed by IPDPS 2026 SME evaluation), at the cost of platform lock-in and opaque binary behavior.

## Architecture & Evolution

### OpenBLAS `0.3.34` & Late-2026 Stability Fixes (Verified)

- **Apple Silicon & ARM64**: Fixed LLVM miscompilation of `CGETF2`/`ZGETF2` on Apple M, fixed `SSYRK` miscalculation on Apple M systems larger than the Mac mini (M-series Pro/Max/Ultra core counts), trimmed macOS `DYNAMIC_ARCH` target lists to macOS-relevant CPUs, fixed `VORTEXM4`/`ARMV9SME` compilation without multithreading, and fixed Qualcomm Oryon cache-size detection on Windows-on-Arm.
- **x86-64 & Compiler Hygiene**: Fixed GCC 15.x miscompilation of small-matrix AVX-512 `SGEMM`, aligned Haswell `SROT`/`DROT` FMA rounding between main loop and tail call, added auto-detection for Intel **Arrow Lake H/U**, **Panther Lake**, **Jasper Lake**, and **Emerald Rapids**, and eliminated a spurious executable stack in `getarch`.
- **DLL / ABI & Wasm**: Renamed static-link `DllMain` on Windows to `OpenBLASDllMain` to prevent symbol collisions when statically linking alongside other C/C++ libraries; promoted WebAssembly to its own `WASM` architecture with `WASM128_GENERIC`; fixed concurrent non-serialized parallel `SYRK` access and `CDOT`/`ZDOT` C-fallback ABI mismatches.

### BLIS vs. OpenBLAS `0.3.34` vs. Apple Accelerate vs. `faer 0.24.4`

| Dimension                     | OpenBLAS `0.3.34`                            | BLIS (`flame/blis`)                          | Apple Accelerate                       | `faer 0.24.4` (Rust)                    |
| ----------------------------- | -------------------------------------------- | -------------------------------------------- | -------------------------------------- | --------------------------------------- |
| **License**                   | BSD-3-Clause                                 | BSD-3-Clause                                 | Proprietary (Apple SDK)                | MIT                                     |
| **ARM SME / AMX (Late 2026)** | `ARMV9SME` / `VORTEXM4` supported            | **Not released** (only exp `flame/blis#921`) | First-party AMX & SME (fastest on M4+) | Pure-Rust SIMD (`pulp`, no SME/AMX yet) |
| **Windows DLL / Static Link** | `OpenBLASDllMain` fix (`0.3.34`)             | Clean C99 framework                          | N/A (Apple only)                       | Zero C/Fortran link issues              |
| **Wasm / Hermetic Nix**       | `WASM128_GENERIC` (C/Fortran build friction) | C99 portable (no Wasm SIMD focus)            | N/A                                    | Native `cargo` + `wasm32` + Nix         |

## Design Trade-Offs & Failure Modes

- **Failure Modes to Watch**:
  1. _Compiler-Induced Kernel Miscompilations_: OpenBLAS `0.3.34` fixes _three_ separate compiler miscompilations (LLVM on Apple M `CGETF2`/`ZGETF2`, GCC 15 on AVX-512 small `SGEMM`, POWER10 `DGEMV`). Pinning exact compiler toolchains in Nix flakes and running the CBLAS/LAPACK `utests` suite on every compiler bump is mandatory.
  2. _BLIS SME Gap_: Choosing BLIS expecting out-of-the-box ARMv9 SME2 or Apple M4 SME acceleration will silently fall back to NEON/SVE until `flame/blis#921` matures and merges.

## Relevance to `developing-today/code` (Nix, Rust, macOS, Homelab)

- **Default Routing Rule**: Use **`faer 0.24.4`** for pure-Rust, Wasm-portable, hermetic Nix linear algebra; dispatch to **Apple Accelerate** on macOS Apple Silicon for heavy dense GEMM; use **OpenBLAS `0.3.34+`** on Linux `x86_64` (Threadripper homelab / Fleet servers) where CBLAS/LAPACK compatibility is required; defer **BLIS** until upstream SME/AMX configs reach stable release.

## Primary Citations

1. [GitHub — OpenMathLib/OpenBLAS Releases](https://github.com/OpenMathLib/OpenBLAS/releases) — `OpenBLASDllMain`, Apple M `CGETF2`/`SSYRK` fixes, GCC 15 AVX-512 fix, `WASM128_GENERIC`, `ARMV9SME`, Arrow/Panther Lake.
2. [OpenBLAS Changelog.txt (`0.3.34`, July 16, 2026)](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt) — Release dates and race-condition fixes.
3. [Arm Learning Paths — SME Insights (Nov 16, 2026)](https://learn.arm.com/insights/sme/) — Confirms BLIS has no released general-purpose SME/SME2 config (`flame/blis#921` experimental).
4. [IPDPS 2026 — Demystifying ARM SME to Optimize GEMM](https://www.computer.org/csdl/proceedings-article/ipdps/2026/060200b233/2hJUChWuiaY) — Apple Accelerate SME performance vs. open-source BLAS and BLIS SME exclusion.
5. [RIKEN Fugaku-NEXT Basic Design Technical Report (May 29, 2026)](https://www.r-ccs.riken.jp/fugaku-next/fugakunext_basicdesign-technicalreport_en.pdf) — Table 3-18 confirming BLIS lacks AMX/SME support.
