# Starter Draft: ScyllaDB Tablets & Per-Tablet Raft vs. CockroachDB & YugabyteDB for `Fleet`/`Super`

- **Slug**: `scylladb-tablets-and-per-tablet-raft-vs-cockroachdb-and-yugabyte-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`scylladb-2026-2-tablets-per-tablet-raft-strong-consistency-and-source-available-licensing-2026.md`](./scylladb-2026-2-tablets-per-tablet-raft-strong-consistency-and-source-available-licensing-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Compare ScyllaDB `2026.2` (Tablets + experimental per-tablet Raft + source-available licensing) against CockroachDB and YugabyteDB (`Apache-2.0` core) for high-write `Fleet` telemetry/event workloads and evaluate whether piggybacked leader-hint routing should be adopted in our internal Rust services.

## Open Questions for `r2` Promotion

1. How does `2026.2` per-tablet Raft p99 write latency compare before and after `2026.3` leader-aware drivers land?
2. Does ScyllaDB's source-available core license disqualify it from any `developing-today/code` deployment profiles compared to Apache-2.0 YugabyteDB?
3. What partition-key bucketing patterns prevent single-tablet hot spots under high-cardinality `Fleet` telemetry?
