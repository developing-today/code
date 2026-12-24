# Starter Draft: Turso Rust SQLite vs. Cloudflare D1 for id, Launchpad & Fleet Edge State

- **Slug**: `turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Turso Database (ex-Limbo, Rust SQLite) & Cloudflare D1 Global Read Replication (2026)](./turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026.md)

## Open Questions to Verify in Next Pass

1. **Turso Crate (`cargo add turso`) Wasm & Triggers/Views Readiness**: Benchmark Turso's Wasm bundle size and Tantivy FTS + `vector32` query latency for `id`, and track when SQL views/triggers/multi-process WAL graduate out of limitation status.
2. **Cloudflare D1 Per-Tenant Sharding + Bookmark Sessions**: Prototype a Launchpad Worker using D1 global read replication (`--read-replication-mode auto`) with bookmark propagation across HTTP requests to measure tail read latency vs. primary-only D1.
3. **Backup & Portability Contract**: Verify exporting D1 SQLite snapshots to R2 and opening them locally with `tursodb` / standard SQLite for vendor-escape verification.
