# Windows `lld-link` `/DEBUG:GHASH` & Reproducible PE/COFF CI Gate for Rust (Starter Draft)

- **Slug**: `windows-lld-link-ghash-and-reproducible-coff-ci-gate-for-rust-starter`
- **Category**: Windows Linker Performance & Reproducible Builds
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Windows PE/COFF Fast Linking (`lld-link` vs. `link.exe`), PDB GHASH, Reproducibility & Rust `windows-msvc` (2026)](./windows-pe-coff-fast-linking-lld-link-vs-msvc-link-and-arm64ec-2026.md)
  - [Wild Linker & `libwild` (2025–2026) vs. `mold` and `lld`](./wild-linker-and-libwild-2025-2026-rust-linker-default-wasm-linker-plugin-lto-kernel-scripts-and-vs-mold-lld-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Standardizing `x86_64-pc-windows-msvc` workspace builds on `lld-link.exe` with `/DEBUG:GHASH` and `/TIMESTAMP` (plus `--time-trace=` CI telemetry) cuts debug PDB merge latency and gives `developing-today/code` reproducible Windows binaries without waiting for `rust-lang/rust#71520` to flip the upstream default.

## Open Questions & Prototype Plan

1. Benchmark `lld-link.exe` (`/DEBUG:GHASH`) vs. MSVC `link.exe` on a full `id` Windows dev + release workspace build.
2. Verify byte-for-byte PE/PDB reproducibility under `/Brepro` + `/TIMESTAMP` and check for `rust-lang/rust#129080` edge cases.
