# Starter Draft: `foundationdb-rs` & Deterministic Simulation Lessons for `Fleet`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
  - [cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md](./cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super.md)

## Goal

Evaluate borrowing FoundationDB's deterministic simulation patterns (`AsyncFileNonDurable` torn writes, `RebootAndDelete` amnesia) into Rust test harnesses for `Fleet` and `id`, and assess `foundationdb-rs` as an Apache-2.0 strict-serializable KV fallback.

## Open Questions for `r2`

1. Which Rust DST crate (`turmoil` vs. `madsim` vs. custom `INetwork`/`IFile` trait) best reproduces FDB's single-seed replay for `id` and `Fleet`?
2. What is the minimum RAM/CPU footprint of a 3-node FoundationDB `7.4` (`Redwood`) cluster on Talos Linux?
3. How mature is `foundationdb-rs` against FDB `7.4` / `8.0` client API versions?
