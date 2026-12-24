---
slug: openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026
title: "OpenBLAS 0.3.30–0.3.33+ (Jun 2025 – 2026): WASM128_GENERIC Target, Apple M4 / ARM SME SGEMM, bfloat16/FP16 & Strided Batched GEMM, DYNAMIC_ARCH Parity & fork()/GEMM Race Fixes"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - openblas-0331-wasm128-and-dynamic-arch-nix-packaging.md
  - zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md
---

# `OpenBLAS` `0.3.30`–`0.3.33+` (Jun 2025 – 2026): `WASM128_GENERIC` Target, Apple M4 / ARM SME `SGEMM`, `bfloat16`/`FP16` & Strided Batched GEMM, `DYNAMIC_ARCH` Parity & `fork()`/`GEMM` Race Fixes

## Summary

Across **`OpenBLAS 0.3.30`** (Jun 19, 2025), **`0.3.31`** (Jan 15, 2026), and subsequent **`0.3.33+`** releases, `OpenMathLib/OpenBLAS` modernized its CPU linear-algebra stack for heterogeneous fleets: promoting WebAssembly to a first-class **`WASM` / `WASM128_GENERIC` target**, adding **`bfloat16` (`BGEMM`/`BGEMV`)**, **`FP16` (`SH`)**, and **`?GEMM_BATCH` / `?GEMM_BATCH_STRIDED`** extensions, fixing **Apple M4 core/cache detection & SME `SGEMM`** selection, closing **`DYNAMIC_ARCH` vs. dedicated-build performance gaps**, and patching **a `0.3.30` GEMM matrix-partitioning race condition**, **concurrent `SYRK` races**, and **multithreaded `fork()` deadlocks**.

## Architecture & Evolution

- **Hardware & `DYNAMIC_ARCH` Coverage**:
  - **WebAssembly**: Dedicated `WASM` architecture and **`WASM128_GENERIC`** SIMD target.
  - **ARM64 & Apple Silicon**: Apple M4 core/cache detection, corrected **SME-based `SGEMM`** selection criteria, Neoverse V2/V3 `BGEMM`/`SBGEMM` optimizations, runtime SVE checks on non-SVE hosts, and restored **Windows-on-ARM `DYNAMIC_ARCH`** builds.
  - **x86_64 & Emerging ISAs**: Intel Arrow Lake auto-detection, RISC-V and LoongArch64 kernel improvements, plus `flang-new` (`INTERFACE64=1`) support.
- **ML/Scientific Extensions & Threading**:
  - Added `bfloat16` (`BGEMM`/`BGEMV`), `FP16` (`SH`), `?GEMM_BATCH` & `?GEMM_BATCH_STRIDED`, multithreaded `SLAED3`/`DLAED3` symmetric eigensolvers, and problem-size thresholds for multithreading in `STRMV`/`DTRMV`/`CHER*`/`SGER` so small matrices stop paying thread-wakeup overhead.

## Design Trade-Offs & Failure Modes

- **Avoid `0.3.30` Unpatched**: `0.3.31` explicitly **reverted a `0.3.30` matrix-partitioning optimization** that caused race conditions and silent invalid GEMM results—always pin `>= 0.3.31` (or latest `0.3.33+`)!
- **Thread-Pool Oversubscription**: When embedding `OpenBLAS` inside Rust `rayon` or `tokio` workers, always set `OPENBLAS_NUM_THREADS=1` (or build single-threaded) to prevent thread contention and post-`fork()` stalls.

## Cross-Platform, Wasm & Android Implications

- `WASM128_GENERIC` and `DYNAMIC_ARCH` ARM64/x86_64 make `OpenBLAS >= 0.3.31` viable as a single Nix-packaged BLAS across Threadripper homelab nodes, Apple Silicon laptops, Android ARM64, and browser Wasm SIMD.

## Concrete Relevance to `developing-today/code`

- **Nix Cache & Rust FFI Pinning**: Pin **[`OpenBLAS >= 0.3.31` (`DYNAMIC_ARCH` + `WASM128_GENERIC`) in our Cloudflare Nix binary cache & benchmark against pure-Rust `faer`](openblas-0331-wasm128-and-dynamic-arch-nix-packaging.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenBLAS 0.3.30` (Jun 19, 2025: Arrow Lake, Apple M4 core/cache detection, `flang-new`), `0.3.31` (Jan 15, 2026: reverted `0.3.30` GEMM partitioning race, `BGEMM`/`BGEMV`, `?GEMM_BATCH`/`?GEMM_BATCH_STRIDED`, `FP16` `SH`, multithreaded `SLAED3`/`DLAED3`, `fork()` deadlock fix, runtime SVE check), and `0.3.33+` (`WASM128_GENERIC` target, Apple M SME `SGEMM`, Windows-on-ARM `DYNAMIC_ARCH` restore, `DYNAMIC_ARCH` CPU-param parity, concurrent `SYRK` fix) are verified directly from `github.com/OpenMathLib/OpenBLAS/releases`, `Changelog.txt`, and Phoronix.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases (`WASM128_GENERIC`, Apple SME, `bfloat16`/`FP16`, `DYNAMIC_ARCH` & Race Fixes)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [GitHub — `OpenBLAS/Changelog.txt` (`0.3.31` Jan 15, 2026: GEMM Race Revert & SVE `DYNAMIC_ARCH` Fix)](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)
- [Phoronix — `OpenBLAS 0.3.30` Release (Jun 19, 2025: Apple M4, Intel Arrow Lake, RISC-V, LoongArch64)](https://www.phoronix.com/news/OpenBLAS-0.3.30)
