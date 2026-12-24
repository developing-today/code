# mold Rust Rewrite & BOLT --emit-relocs Linker Matrix for Fleet (Starter Draft)

- **Slug**: `mold-rust-rewrite-and-bolt-emit-relocs-linker-matrix-starter`
- **Category**: Linker Selection & Release Pipelines
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [mold 2.42.1 C++→Rust Rewrite & --emit-relocs Fix vs. wild & rust-lld (2026)](./mold-2421-rust-rewrite-emit-relocs-fix-vs-wild-and-rust-lld-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Formalize the two-tier linker policy for `developing-today/code`:

1. **Release & BOLT**: Pin `rust-lld` for deterministic `-Wl,--emit-relocs` + ThinLTO + BOLT pipelines.
2. **Local Dev**: Benchmark `wild` vs. `mold 2.42.1` (and track the upcoming Rust-rewritten `mold` release) on workspace incremental rebuilds.
