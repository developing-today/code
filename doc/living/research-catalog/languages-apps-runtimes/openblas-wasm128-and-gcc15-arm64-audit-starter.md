# Starter Draft: OpenBLAS `WASM128_GENERIC` & GCC 15 ARM64 `DDOT` Audit for Nix Closures

- **Slug**: `openblas-wasm128-and-gcc15-arm64-audit-starter`
- **Category**: Numerical Libraries, SIMD & ABI Boundaries
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Article**: [OpenBLAS `0.3.29`–`0.3.32` Refresh](./openblas-0329-to-0332-wasm128-arm64-sve-and-gcc15-fixes-2026-refresh.md)
- **Tracking**: `Refs #20785`

## Scope & Action Plan

1. **Nix `aarch64-linux` GCC 15 Check**: Verify any OpenBLAS derivation built with GCC 15 includes the ARM64 non-SVE/non-unit-stride SVE `DDOT` miscompilation workaround (`0.3.32` + patch) and passes CBLAS `utests`.
2. **Boundary Policy**: Standardize on `faer` for pure-Rust Wasm/Android linear algebra and OpenBLAS `0.3.32+` for Python/LAPACK workloads.
