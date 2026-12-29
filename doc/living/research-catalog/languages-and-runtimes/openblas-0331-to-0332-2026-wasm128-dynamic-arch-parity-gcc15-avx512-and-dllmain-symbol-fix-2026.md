---
slug: openblas-0331-to-0332-2026-wasm128-dynamic-arch-parity-gcc15-avx512-and-dllmain-symbol-fix-2026
title: "OpenBLAS 0.3.31–0.3.32 (Jan–Mar 2026): WASM128_GENERIC Target, DYNAMIC_ARCH Parity, GCC 15 AVX-512 SGEMM Fix, ARMV9SME & OpenBLASDllMain Isolation"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - openblas-0332-wasm128-and-nix-dynamic-arch-pinning.md
  - android-16kb-elf-page-size-enforcement-and-rust-so-release-profiles-2025-2026.md
---

# `OpenBLAS` `0.3.31`–`0.3.32` (Jan–Mar 2026): `WASM128_GENERIC` Target, `DYNAMIC_ARCH` Parity, `GCC 15` AVX-512 SGEMM Fix, `ARMV9SME` & `OpenBLASDllMain` Isolation

## Summary

Across **`OpenBLAS 0.3.31`** (Jan 15, 2026) and **`0.3.32`** (Mar 23, 2026), the flagship BSD-licensed BLAS/LAPACK library promoted WebAssembly SIMD to its own **`WASM` / `WASM128_GENERIC`** architecture target, closed performance gaps between **`DYNAMIC_ARCH`** and single-target builds, fixed a **GCC `15.x` AVX-512 small-matrix `SGEMM` miscompilation** and concurrent **`SYRK`** race, renamed static Windows `DllMain` to **`OpenBLASDllMain`** to stop symbol collisions, and expanded `ARMV9SME`, `Neoverse V2`/`V3`, `Cortex-A725`/`X925`, `AmpereOne`, and `Intel Arrow Lake`/`Panther Lake` autodetection.

## Architecture & Evolution

- **Portable `DYNAMIC_ARCH` & `WASM128_GENERIC` (`0.3.32`)**:
  - Exposed additional CPU-specific parameters to `DYNAMIC_ARCH` so universal Nix/Linux binary-cache builds match dedicated per-CPU tuning without illegal-instruction crashes on older hosts (improved non-AVX fallback to `Nehalem`).
  - Dedicated `WASM` / `WASM128_GENERIC` architecture enables portable 128-bit WebAssembly SIMD linear algebra.
- **Correctness, Concurrency & ABI Hygiene**:
  - Fixed non-serialized concurrent accesses to parallelized `SYRK`, a `CDOT`/`ZDOT` C-fallback ABI mismatch, a `GCC 15.x` miscompilation of small AVX-512 `SGEMM`, and `Haswell` `SROT`/`DROT` FMA tail rounding drift.
  - Renamed Windows static `DllMain` to **`OpenBLASDllMain`**, eliminating link-time clashes when embedding `OpenBLAS` alongside other static C/Rust libraries.
  - Supports up to `1024` CPUs / `128` NUMA nodes on Linux `x86_64` via `BIGNUMA=1` (with `NO_AFFINITY=1` default to avoid pinning conflicts with container/Rust runtimes).

## Design Trade-Offs & Failure Modes

- **Oversubscription with Rust/Rayon/Tokio**: Always set `OPENBLAS_NUM_THREADS=1` (or build single-threaded) when invoking `OpenBLAS` from `Rayon`/async Rust worker pools so BLAS threads don't thrash against app threads.
- **Aggressive `-march=native` in Shared Caches**: Building `OpenBLAS` with host-specific flags inside shared Nix/Cloudflare binary caches causes `SIGILL` on heterogeneous nodes—always build with `DYNAMIC_ARCH=1` for shared caches!

## Cross-Platform, Wasm & Android Implications

- `0.3.32` spans Linux `x86_64` (Threadripper/AVX-512), `aarch64` (`Neoverse V2`/`V3`, `ARMV9SME`, Android `Cortex-A725`/`X925`), `riscv64` (`RVV`), Windows-on-Arm (`LLVM`), and `WASM128_GENERIC`.

## Concrete Relevance to `developing-today/code`

- **Nix Binary Cache & Wasm Math**: Pin **[`OpenBLAS 0.3.32` with `DYNAMIC_ARCH=1` and `WASM128_GENERIC` in Nix](openblas-0332-wasm128-and-nix-dynamic-arch-pinning.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenBLAS 0.3.31` (Jan 15, 2026) and `0.3.32` (Mar 23, 2026) changes (`WASM128_GENERIC`, `DYNAMIC_ARCH` parameter parity, `SYRK` concurrency fix, `CDOT`/`ZDOT` ABI fix, `GCC 15.x` AVX-512 `SGEMM` fix, `OpenBLASDllMain` rename, `ARMV9SME`/`Neoverse V2`/`V3`/`Cortex-A725`/`X925`/`Arrow Lake`/`Panther Lake`, and `BIGNUMA=1` `1024`-CPU / `128`-NUMA metadata) are verified from `github.com/OpenMathLib/OpenBLAS/releases`, `Changelog.txt`, and `sourceforge.net/projects/openblas.mirror/files/v0.3.32/`.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases (`v0.3.32` Release Notes)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [SourceForge — `OpenBLAS v0.3.32` Files & Full Changelog (Mar 23, 2026)](https://sourceforge.net/projects/openblas.mirror/files/v0.3.32/)
- [GitHub — `OpenBLAS/Changelog.txt` (`0.3.31` Jan 15, 2026)](https://github.com/xianyi/OpenBLAS/blob/develop/Changelog.txt)
