---
slug: openblas-0330-to-0333-dynamic-arch-sme-rvv-bignuma-pitfalls-2026
title: "OpenBLAS 0.3.30–0.3.33 (2025–2026): DYNAMIC_ARCH Dispatch, ARMv9 SME/SVE SIGILL, bfloat16/FP16 & BIGNUMA (>256 Cores)"
category: runtimes
lane: languages-apps-runtimes
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - openblas-vs-faer-pure-rust-for-fleet-and-nix.md
  - ../crosscutting/native-abi-and-simd-safety.md
---

# `OpenBLAS 0.3.30`–`0.3.33` (2025–2026): `DYNAMIC_ARCH` Dispatch, ARMv9 `SME`/`SVE` `SIGILL`, `bfloat16`/`FP16` & `BIGNUMA` (`>256` Cores)

## Summary

Between June 2025 and late 2026, **`OpenBLAS`** (`BSD-3-Clause`, GotoBLAS2 lineage) shipped `0.3.30` through `0.3.33`, expanding hardware coverage (`Apple M4`/Linux M-series, `AmpereOne`, Intel `Arrow Lake` & `Lunar Lake`, `RVV 1.0` `ZVL128B`/`ZVL256B`, and automatic `BIGNUMA` for `>256` CPU cores) and adding **`bfloat16` (`BGEMM`/`BGEMV`)**, **`FP16` (`SH` prefix)**, and **`?GEMM_BATCH`/`?GEMM_BATCH_STRIDED`** extensions—while exposing critical **`DYNAMIC_ARCH` runtime-dispatch hazards** on heterogeneous ARMv9/VM and RISC-V hosts.

## Architecture & Evolution

- **Release Milestones**:
  - **`0.3.30` (Jun 19, 2025)**: Intel Arrow Lake & Apple M4 core/cache detection, LLVM `flang-new` detection, GCC 15 MinGW fixes.
  - **`0.3.31` (Jan 15–16, 2026)**: Added `bfloat16` (`BGEMM`/`BGEMV`), `FP16` (`SH` prefix), `?GEMM_BATCH` & `?GEMM_BATCH_STRIDED` CBLAS interfaces, multithreaded `SLAED3`/`DLAED3` symmetric eigensolvers, `fork()` deadlock fix, Apple M Linux & AmpereOne & Intel Core Ultra 200V (`Lunar Lake`) auto-detection, and `ARMV9SME` kernels.
  - **`0.3.32`–`0.3.33` (2026)**: Improved Intel CPU detection, **`BIGNUMA`** automatic support for `>256` CPU cores, and `DYNAMIC_ARCH` SME/SVE & Windows-on-Arm fixes.

## Design Trade-Offs & Failure Modes

- **ARMv9 `SME`-Without-`SVE` `SIGILL` (`OpenMathLib/OpenBLAS#6011`, Sep 4, 2026)**: On AArch64 Linux VMs running on macOS where `HWCAP_SME` was exposed without `HWCAP_SVE`, `DYNAMIC_ARCH` dispatched `ARMV9SME` (which requires both `SVE+SME`), crashing with `Illegal instruction` coredumps.
- **Silent Numerical Corruption (`OpenMathLib/OpenBLAS#5408`)**: In `0.3.30`, an uninitialized vector register in the `RVV` `gemv_n` kernel produced healthy-looking `~8.5 GFLOP/s` runs whose HPL residuals were completely invalid (fixed in `0.3.31`).
- **Concurrency & Compiler Bugs**: `0.3.31` reverted a `0.3.30` matrix-partitioning optimization that caused GEMM race conditions, fixed level-3 BLAS non-unified lock races, and worked around a `GCC 15` `DDOT` kernel miscompilation.

## Cross-Platform, Wasm & Android Implications

- `DYNAMIC_ARCH` simplifies binary distribution (Linux/Windows/macOS/Nix) at the cost of larger shared objects and subtle runtime CPU-probing bugs; Wasm targets cannot use OpenBLAS's assembly kernels and benefit from pure-Rust linear algebra.

## Concrete Relevance to `developing-today/code`

- **Nix / `Fleet` / Homelab**: Pin `OpenBLAS >= 0.3.31` (or `0.3.33` for `>256`-core / Apple Silicon VM safety), always gate BLAS upgrades on numerical residual tests, and compare **[`OpenBLAS` vs. pure-Rust `faer`](openblas-vs-faer-pure-rust-for-fleet-and-nix.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `OpenBLAS 0.3.30` (Jun 19, 2025) and `0.3.31` (Jan 15–16, 2026) release notes, `0.3.33` `BIGNUMA` (`>256` cores), `BGEMM`/`BGEMV`/`FP16`/`?GEMM_BATCH_STRIDED`, `SLAED3`/`DLAED3` multithreading, `#6011` (`HWCAP_SME` without `HWCAP_SVE` `SIGILL`), `#5408` (`RVV` `gemv_n` uninitialized register bug), and `GCC 15` `DDOT` workaround are verified from `github.com/OpenMathLib/OpenBLAS` and Phoronix.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases (`0.3.30`–`0.3.33` Changelogs)](https://github.com/OpenMathLib/OpenBLAS/releases)
- [GitHub Issue `OpenMathLib/OpenBLAS#6011` — `ARMV9SME` `Illegal instruction` on AArch64 VM without `HWCAP_SVE` (Sep 4, 2026)](https://github.com/OpenMathLib/OpenBLAS/issues/6011)
- [Phoronix — `OpenBLAS 0.3.31` Release Coverage (Jan 16, 2026)](https://www.phoronix.com/news/OpenBLAS-0.3.31)
- [Phoronix — `OpenBLAS 0.3.30` Release Coverage (Jun 19, 2025)](https://www.phoronix.com/news/OpenBLAS-0.3.30)
