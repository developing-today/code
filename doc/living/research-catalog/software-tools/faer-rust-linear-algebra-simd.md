# `faer` & `gemmkit`: Pure-Rust Dense Linear Algebra & Pulp SIMD Dispatch

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Pure-Rust linear algebra eliminates C/Fortran build dependencies and simplifies Wasm32 and mobile packaging, but the 2026 `tenferro-rs` audit revealed major caveats: **`faer` 0.24** moved to Codeberg (leaving GitHub as an unmonitored mirror) and currently lacks hand-tuned `aarch64` NEON kernels, whereas **`gemmkit` (0.1.x)** supplies `x86_64`, `aarch64 NEON`, and `wasm32 simd128` GEMM with a zero-copy `faer` adapter ([tenferro-rs #1660](https://github.com/tensor4all/tenferro-rs/issues/1660)).

## Research Questions for `r2` Promotion

1. **Benchmarking `faer` + `gemmkit` vs. OpenBLAS**: Measure `f32`/`f64` GEMM and SVD/QR throughput on `x86_64` AVX-512, ARM64 NEON, and `wasm32 simd128`.
2. **Maintenance & Bus-Factor Risk**: Track `faer` Codeberg governance vs. `gemmkit` and `pulp` stability.
3. **Wasm32 & Android Binary Size**: Measure stripped `.wasm` and `.so` sizes compared to OpenBLAS / BLIS.

## Related Catalog Entries

- [OpenBLAS vs. BLIS & Faer: SIMD GEMM & Dynamic Dispatch](../software-tools/openblas-blis-faer-simd-gemm-dispatch.md)

## Initial Sources

- [tensor4all/tenferro-rs Issue #1660 — CPU linalg backend strategy (Aug 12, 2026)](https://github.com/tensor4all/tenferro-rs/issues/1660)
