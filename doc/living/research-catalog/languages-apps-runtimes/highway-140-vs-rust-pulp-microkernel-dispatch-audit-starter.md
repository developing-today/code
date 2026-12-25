# Highway 1.4.0 vs. Rust pulp Microkernel Dispatch Audit (Starter Draft)

- **Slug**: `highway-140-vs-rust-pulp-microkernel-dispatch-audit-starter`
- **Category**: SIMD Dispatch & FFI Boundaries
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Google Highway 1.4.0 (SVE/i8mm, AVX10.2, RVV & NUMA Topology) vs. Rust `pulp` (Late 2026 Refresh)](./google-highway-140-sve-i8mm-avx102-numa-topology-and-rust-pulp-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Define when `developing-today/code` stays pure-Rust (`pulp`) vs. wrapping Google Highway `1.4.0`:

1. **Pure-Rust Default**: Keep `id`/`fleet` crates on `pulp` for zero-C++ Nix & Wasm builds.
2. **C++ Escape Hatch**: Prototype a thin C-ABI Highway `1.4.0` benchmark only if `VQSort`, `i8mm`, or `AVX10.2` shows a verified >2× hot-path win.
