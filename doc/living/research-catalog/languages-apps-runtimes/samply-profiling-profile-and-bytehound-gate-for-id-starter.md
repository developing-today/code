# `samply` `profiling` Cargo Profile & `bytehound` Zero-Alloc Gate for `id` (Starter Draft)

- **Slug**: `samply-profiling-profile-and-bytehound-gate-for-id-starter`
- **Category**: Developer Profiling & Zero-Allocation Verification
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [`samply` & `bytehound` vs. Linux `perf` (2026)](./samply-and-bytehound-rust-cpu-memory-profiling-vs-perf-2026.md)
  - [Divan & CodSpeed vs. Gungraun for `id`, `fleet` & PGO CI Gates (2026)](./divan-and-codspeed-vs-gungraun-for-id-fleet-and-pgo-ci-gates-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Adding a shared `[profile.profiling]` Cargo profile for `samply` alongside a Linux `bytehound` allocation-free smoke check gives `id` and ROC Arcade fast local CPU/lock/heap visibility without replacing `gungraun` or `perf` in CI.

## Open Questions & Prototype Plan

1. Add `[profile.profiling]` (`inherits = "release"`, `debug = true`) and verify `samply record` inline stack resolution on Linux and macOS.
2. Run `bytehound` against an `id` sync/frame hot loop to verify zero unexpected heap allocations.
