---
slug: openblas-0331-wasm128-and-dynamic-arch-nix-packaging
title: "Pinning OpenBLAS >= 0.3.31 (DYNAMIC_ARCH + WASM128_GENERIC) in Nix & Benchmarking vs. Pure-Rust faer"
category: languages-apps-runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md
---

# Pinning `OpenBLAS >= 0.3.31` (`DYNAMIC_ARCH` + `WASM128_GENERIC`) in Nix & Benchmarking vs. Pure-Rust `faer`

## Starter Summary

Applies [`OpenBLAS 0.3.30`–`0.3.33+` (`WASM128_GENERIC`, Apple SME, `bfloat16`, `0.3.31` GEMM race revert)](openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md) to our Cloudflare Nix cache and Rust numerical crates.

## Key Questions for `r2` Promotion

1. **Zero-`0.3.30` Policy**: Verify `nixpkgs` / flake pins use `OpenBLAS >= 0.3.31` to exclude the reverted `0.3.30` GEMM race.
2. **Thread Oversubscription**: Benchmark `OPENBLAS_NUM_THREADS=1` inside `rayon` vs. pure-Rust `faer` on Threadripper & Apple M4.

## Primary Citations

- [GitHub — `OpenMathLib/OpenBLAS` Releases](https://github.com/OpenMathLib/OpenBLAS/releases)
