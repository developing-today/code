---
slug: faer-024-vs-openblas-0331-for-rust-ml-and-nix-packaging
title: "Comparing Pure-Rust faer 0.24 vs. OpenBLAS 0.3.31 for Zero-FFI Rust Math & Nix Cross-Builds"
category: runtimes
lane: languages-apps-runtimes
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md
---

# Comparing Pure-Rust `faer 0.24` vs. `OpenBLAS 0.3.31` for Zero-FFI Rust Math & Nix Cross-Builds

## Starter Summary

Compares [pure-Rust `faer 0.24` / `colmat` vs. `OpenBLAS 0.3.31`](openblas-0331-vs-pure-rust-faer-024-oxiblas-and-colmat-linear-algebra-2026.md) for numerical/ML Rust crates in `developing-today/code` targeting NixOS, Android, and Wasm.

## Key Questions for `r2` Promotion

1. **Threadripper Benchmark**: Measure `faer 0.24` vs. `OpenBLAS 0.3.31` on Threadripper x86-64 with explicit `rayon` thread pools.
2. **Binary & Build Footprint**: Compare pure-Rust Nix closure size against OpenBLAS + `gfortran` runtime closures.

## Primary Citations

- [Lib.rs — `faer` `0.24.4`](https://lib.rs/crates/faer)
