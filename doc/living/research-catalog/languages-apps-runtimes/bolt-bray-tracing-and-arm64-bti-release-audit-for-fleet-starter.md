# BOLT BRay Tracing & ARM64 BTI Release Audit for Fleet (Starter Draft)

- **Slug**: `bolt-bray-tracing-and-arm64-bti-release-audit-for-fleet-starter`
- **Category**: Performance Engineering & Binary Hardening
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [LLVM BOLT Late-2026 RFCs: Stripped ELF PLO (StripCLO), BRay Tracing, Parallel DWARF & ARM64 BTI/PAC-Ret](./llvm-bolt-stripped-elf-plo-bray-tracing-parallel-dwarf-and-arm64-bti-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Audit LLVM BOLT release-pipeline options for `fleet` and `id` native binaries:

1. **Keep `-Wl,--emit-relocs` on First-Party Builds**: Measure `--lite` vs. `--lite=0` ELF size delta (including `.bolt.org.*` overhead) alongside `gungraun`/benchmark throughput gains.
2. **ARM64 BTI/`pac-ret` & BRay Readiness**: Verify BTI/`OpNegateRAState` compatibility on hardened ARM64 targets and track upstream `BRay` post-link tracing merges.
