# Starter: OpenBLAS `0.3.34`/`0.3.35` Zen 4/5 & Apple M Nix CI Audit

- **Slug**: `openblas-0335-zen5-and-apple-m-nix-ci-audit-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b061`
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [OpenBLAS `0.3.33`–`0.3.34` (Jul 2026) & `0.3.35` Queue Refresh: Concurrency, Fil-C, Zen 4/5 & Windows LLVM AVX-512](./openblas-0334-to-0335-2026-zen5-apple-m-ssyrk-and-llvm-avx512-refresh.md)
  - [OpenBLAS 0.3.34 (July 2026), BLIS & Apple Accelerate ARM SME/AMX Landscape (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
  - [faer 0.24.4 vs. OpenBLAS 0.3.33: Pure-Rust SIMD Microkernels & Nix/Wasm](./faer-0244-vs-openblas-0333-2025-2026-pure-rust-simd-linear-algebra-microkernels-and-hermetic-nix-wasm-builds-2026.md)

## Goal

Audit Nixpkgs/CI OpenBLAS pinning across AMD Zen 4/5 Linux, macOS Apple Silicon, Windows LLVM, and Android cross-builds, and wire safe `XERBLA` error trapping for any native BLAS wrappers.

## Proposed Checks

1. **Version Floor & Zen 4/5 Guard**: Enforce OpenBLAS `>= 0.3.34` (macOS Clang C11 race fix, Apple M `SSYRK`/`CGETF2`, Windows LLVM AVX-512 workaround), forbid `OPENBLAS_CORETYPE` overrides on Zen 4/5 until `OpenMathLib/OpenBLAS#6013` / `0.3.35` lands, and track the `0.3.35` tag.
2. **Android & Wasm Policy**: Exclude ARMv9 SME in generic Android NDK builds (matching `vcpkg`'s `android-exclude-sme.diff`) and prefer pure-Rust `faer` for Wasm and hermetic `id`/`Fleet` crates.
3. **Custom `XERBLA` Hook**: Register `0.3.34`'s overridable `XERBLA` handler in any FFI wrapper so bad BLAS arguments return Rust `Err` instead of terminating the process.
