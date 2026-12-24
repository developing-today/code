# Starter Draft: `Gungraun 0.19` CI Instruction-Count & `DHAT` Regression Gate for `id` and `Roc`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md](./gungraun-018-to-019-2025-2026-deterministic-valgrind-callgrind-linux-perf-and-ci-regression-gates-2026.md)
  - [rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md](./rust-global-allocator-benchmark-mimalloc-v3-vs-jemalloc-for-id-and-fleet.md)

## Goal

Design a hermetic Nix-pinned **Gungraun `0.19`** CI benchmark harness using Valgrind `Callgrind` (`Ir`) + `DHAT` (heap bytes/allocations) on shared runners and Linux `perf` on self-hosted Threadripper runners.

## Open Questions for `r2`

1. What `Soft` vs. `Hard` `ToolRegression` percentage thresholds catch real `id` CRDT/hashing regressions without false positives across rustc upgrades?
2. How does `gungraun-summary` `v7` JSON integrate with GitHub PR comments or `bencher`?
3. Can `--valgrind-runner` wrap our Nix sandbox cleanly for reproducible local runs on macOS/Linux dev boxes?
