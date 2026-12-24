---
slug: openblas-0332-wasm128-and-nix-dynamic-arch-pinning
title: "Pinning OpenBLAS 0.3.32 (DYNAMIC_ARCH=1 & WASM128_GENERIC) in Nix Binary Caches"
category: languages-and-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0331-to-0332-2026-wasm128-dynamic-arch-parity-gcc15-avx512-and-dllmain-symbol-fix-2026.md
---

# Pinning `OpenBLAS 0.3.32` (`DYNAMIC_ARCH=1` & `WASM128_GENERIC`) in Nix Binary Caches

## Starter Summary

Applies [`OpenBLAS 0.3.32` (`WASM128_GENERIC`, `DYNAMIC_ARCH` parity, `GCC 15` AVX-512 fix, `OpenBLASDllMain`)](openblas-0331-to-0332-2026-wasm128-dynamic-arch-parity-gcc15-avx512-and-dllmain-symbol-fix-2026.md) to shared Nix/Cloudflare binary caches and `wasm32` math modules.

## Key Questions for `r2` Promotion

1. **Thread-Pool Isolation**: Enforce `OPENBLAS_NUM_THREADS=1` defaults in Rust `Rayon`/`Tokio` wrappers.
2. **Wasm SIMD Benchmark**: Measure `WASM128_GENERIC` `SGEMM` throughput vs. pure-Rust `faer` in browser `wasm32`.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases)
