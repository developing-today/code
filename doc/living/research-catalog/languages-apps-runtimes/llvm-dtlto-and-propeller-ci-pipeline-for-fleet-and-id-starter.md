# LLVM `DTLTO` & Propeller CI Pipeline for `fleet` and `id` (Starter Draft)

- **Slug**: `llvm-dtlto-and-propeller-ci-pipeline-for-fleet-and-id-starter`
- **Category**: Build-Farm Distributed LTO & Release Optimization
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [LLVM Propeller & Integrated Distributed ThinLTO (`DTLTO`) vs. LLVM BOLT & AutoFDO (2026)](./llvm-propeller-and-dtlto-distributed-thinlto-vs-bolt-2026.md)
  - [LLVM BOLT Stripped-ELF PLO, Bray Tracing, Parallel DWARF & ARM64 BTI (2026)](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Using LLVM's `DTLTO` JSON distributor protocol for C/C++ native dependencies on homelab/Nix builders—while keeping Rust release binaries on `cargo-pgo` + BOLT until Propeller + `rustc` basic-block sections stabilize—gives `fleet` and `id` fast distributed ThinLTO without bespoke Ninja thin-link graphs.

## Open Questions & Prototype Plan

1. Benchmark `llvm/utils/dtlto/local.py` vs. a custom SSH/NATS-dispatched distributor on a multi-node homelab Nix build.
2. Track upstream LLVM Propeller basic-block-section support inside `DTLTO` and `rustc` `-Z` flags.
3. Add a compile-time ceiling gate in CI so AutoFDO/Profi regressions fail fast.
