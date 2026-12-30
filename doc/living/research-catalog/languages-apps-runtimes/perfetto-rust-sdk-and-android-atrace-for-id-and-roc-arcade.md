# Starter Draft: Perfetto Rust SDK (`perfetto-sdk`) & Android `ATrace` Instrumentation for `id` and `Roc` Arcade

- **Slug**: `perfetto-rust-sdk-and-android-atrace-for-id-and-roc-arcade`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Design a low-overhead Perfetto tracing layer for `id` (Linux + Android) and `Roc` arcade native hosts, comparing `perfetto-sdk` native Rust bindings against `tracing` + Android `ATrace`, plus a reproducible PerfettoSQL query pack for p95/p99 frame and startup budgets.

## Open Questions for `r2` Promotion

1. What is the per-span CPU/instruction overhead (`gungraun`) of `perfetto-sdk v0.1.0` when tracing is disabled vs. active in a 60–120 FPS `Roc` arcade loop?
2. How cleanly does `perfetto-sdk` cross-compile in our Nix + Android NDK (16 KB ELF alignment) build graph compared to `ATrace`?
3. Which PerfettoSQL standard-library modules best detect main-thread JNI/SQLite stalls on Android and `tokio`/scheduler tail latency on `Fleet` Linux nodes?
