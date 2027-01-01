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

## Living Roc Host ABI Cross-Reference

Wasm and native ARM64/x86_64 numerical and host workloads under `pkgs/id/` (alongside the OpenBLAS `WASM128_GENERIC` and GCC 15 ARM64 boundary checks) run over host platforms implementing the living Roc host ABI contracts audited at `cb6612ec44e6`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).
