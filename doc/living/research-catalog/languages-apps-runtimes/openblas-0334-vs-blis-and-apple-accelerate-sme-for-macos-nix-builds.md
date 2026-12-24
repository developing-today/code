# Starter Draft: OpenBLAS 0.3.34 vs. BLIS & Apple Accelerate SME for macOS & Nix Builds

- **Slug**: `openblas-0334-vs-blis-and-apple-accelerate-sme-for-macos-nix-builds`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [OpenBLAS 0.3.34, BLIS & Apple Accelerate ARM SME/AMX Landscape (2026 Refresh)](./openblas-0334-blis-and-apple-accelerate-sme-blas-2026-refresh.md)
- **Related Articles**:
  - [Starter: `faer 0.24.4` Pure-Rust SIMD Linear Algebra vs. OpenBLAS for Nix & Wasm](./starter-faer-0244-pure-rust-simd-linear-algebra-vs-openblas-for-nix-and-wasm-2026.md)
  - [OpenBLAS 0.3.31 WASM128 & `DYNAMIC_ARCH` Nix Packaging](./openblas-0331-wasm128-and-dynamic-arch-nix-packaging.md)

## Evaluation Scope

Define a clean Cargo/Nix feature matrix routing linear algebra to **`faer 0.24.4`** (default portable/Wasm), **Apple Accelerate** (macOS Apple Silicon SME/AMX), and **OpenBLAS `0.3.34+`** (Linux Threadripper/x86-64 CBLAS/LAPACK), while tracking `flame/blis#921` SME maturation.

## Open Questions to Verify in Next Pass

1. **Nixpkgs OpenBLAS Version**: Confirm `0.3.34` (with Apple M `CGETF2`/`SSYRK` and GCC 15 AVX-512 fixes) is active in our pinned `nixpkgs` revision.
2. **Windows Static Linking**: Verify `OpenBLASDllMain` eliminates previous duplicate-symbol failures in Windows cross-builds.
