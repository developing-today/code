# Starter: `faer` 0.24.4 Pure-Rust SIMD Linear Algebra vs. OpenBLAS for Nix and Wasm (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [`faer` (`0.24.4`) vs. OpenBLAS (`0.3.33`) Deep Dive](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)

## Adoption Checklist

1. **Start with `faer 0.24.4+` (MIT, MSRV 1.84)**: Use pure-Rust `faer` for GEMM, LU, QR, Cholesky, and SVD so Nix, `musl`, Android, and Wasm builds stay 100% free of `gfortran` and `libopenblas.so`.
2. **Bridge existing array crates with `faer-ext 0.8.0`**: Zero-copy arbitrary-stride views avoid temporary buffer allocations when interoperating with `ndarray` or `nalgebra`.
3. **Benchmark before pulling in OpenBLAS**: Only add `openblas-src 0.10.16` / [OpenBLAS `0.3.33`](./openblas-0330-to-0333-2025-2026-wasm128-generic-apple-m4-sme-bfloat16-fp16-dynamic-arch-sve-and-fork-gemm-race-fixes-2026.md) if profiling confirms hardware-specific Apple M4 SME, ARM SVE, or `bfloat16` assembly kernels meaningfully outperform `faer`'s runtime SIMD microkernels on your target CPU.
