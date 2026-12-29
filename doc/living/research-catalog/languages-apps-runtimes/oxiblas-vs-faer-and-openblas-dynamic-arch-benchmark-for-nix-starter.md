# OxiBLAS vs. faer & OpenBLAS DYNAMIC_ARCH Benchmark for Nix (Starter Draft)

- **Slug**: `oxiblas-vs-faer-and-openblas-dynamic-arch-benchmark-for-nix-starter`
- **Category**: Linear Algebra Benchmarks & Nix Packaging
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Pure-Rust BLAS & Dynamic-Arch Dispatch (2026): OxiBLAS, faer & OpenBLAS 0.3.32–0.3.34 on Zen 5 & Apple Silicon](./oxiblas-faer-and-openblas-dynamic-arch-zen5-apple-silicon-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Run a reproducible Nix benchmark comparing pure-Rust and C/Fortran BLAS across homelab hardware:

1. **Independent Matrix**: Benchmark `faer`, `OxiBLAS`, and OpenBLAS `>= 0.3.34` (checking actual `OPENBLAS_CORETYPE` selection vs. `Cooperlake`/`armv8` fallbacks) on Zen 5 and Apple Silicon.
2. **Packaging Footprint**: Compare closure size, cross-compilation speed (`wasm32`, ARM64 Android), and static-linking hygiene.
