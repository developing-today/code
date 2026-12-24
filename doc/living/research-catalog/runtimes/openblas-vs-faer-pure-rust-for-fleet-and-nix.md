---
slug: openblas-vs-faer-pure-rust-for-fleet-and-nix
title: "Comparing OpenBLAS 0.3.33 (DYNAMIC_ARCH) vs. Pure-Rust faer for Fleet & Nix Reproducibility"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0330-to-0333-dynamic-arch-sme-rvv-bignuma-pitfalls-2026.md
---

# Comparing `OpenBLAS 0.3.33` (`DYNAMIC_ARCH`) vs. Pure-Rust `faer` for `Fleet` & Nix Reproducibility

## Starter Summary

Evaluates when to link [`OpenBLAS 0.3.33`](openblas-0330-to-0333-dynamic-arch-sme-rvv-bignuma-pitfalls-2026.md) vs. pure-Rust `faer` across Nix x86_64/ARM64/Wasm builds to eliminate C/Fortran FFI and `DYNAMIC_ARCH` `SIGILL` traps.

## Key Questions for `r2` Promotion

1. **Throughput Parity**: Benchmark `SGEMM`/`DGEMM` and eigensolvers on x86_64 AVX2/AVX-512 and Apple Silicon / AArch64 VMs.
2. **Nix Closure & Wasm**: Compare binary cache closure size and cross-compilation ergonomics.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases)
