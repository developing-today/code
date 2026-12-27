# Starter Draft: `cargo-nextest` Archive Sharding & Perfetto CI Pipeline for `developing-today/code`

- **Slug**: `cargo-nextest-archive-sharding-and-perfetto-ci-for-developing-today-code`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md`](./cargo-nextest-09152-process-isolation-record-replay-perfetto-and-rustsec-2026-0412-2026.md), [`perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md`](./perfetto-v59-android-linux-tracing-rust-sdk-and-perfettosql-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Evaluate and prototype `.config/nextest.toml` (`nextest-version = "0.9.152"` to enforce the `RUSTSEC-2026-0412` fix) with build-once `.tar.zst` archives, `--partition slice:m/n` CI sharding, separate `cargo test --doc` coverage, and Perfetto trace exports for `developing-today/code` Rust workspaces.

## Open Questions for `r2` Promotion

1. What wall-clock CI speedup does `cargo nextest archive` + 4-way `slice:m/4` achieve vs. `cargo test` across `id`, `fleet`, `super`, and `launchpad` crates?
2. Which integration tests rely on shared in-process singletons or `CARGO_BIN_EXE_*` (requiring migration to `NEXTEST_BIN_EXE_*` or nextest `setup-scripts` / test groups)?
3. Can we publish Perfetto trace artifacts from slow CI runs and query top-10 straggler tests automatically with PerfettoSQL?
