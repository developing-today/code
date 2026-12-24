# Starter Draft: Google Highway `1.4.0` (`vqsort` / `wasm128`) vs. Rust `pulp` & OpenBLAS for SIMD Kernels

- **Slug**: `google-highway-140-vs-rust-pulp-and-openblas-for-simd-kernels-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md`](./google-highway-140-length-agnostic-simd-runtime-dispatch-and-wasm128-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Benchmark Google Highway `1.4.0` (`HWY_DYNAMIC_DISPATCH` over C ABI, `vqsort`, `wasm128`) against pure-Rust `pulp`/`faer` and OpenBLAS `0.3.33` on vector-distance, sorting, and DSP kernels across x86-64 AVX-512, ARM64 NEON, and `wasm32`.

## Open Questions for `r2` Promotion

1. Does Highway's `vqsort` or vectorized `Exp`/`Log` justify an `extern "C"` C++ FFI boundary vs. pure-Rust `pulp` on our workloads?
2. What is the `.text` size overhead of multi-target `HWY_DYNAMIC_DISPATCH` in Nix release binaries?
3. How does Highway `wasm128` compare to Rust `-C target-feature=+simd128` in browser benchmarks?
