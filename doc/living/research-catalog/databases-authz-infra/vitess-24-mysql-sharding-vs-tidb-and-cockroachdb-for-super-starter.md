# Vitess `v24` (MySQL Horizontal Sharding) vs. TiDB and CockroachDB for `super` — Starter Draft

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md](./vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick comparison of **Vitess `v23`–`v24` (`v25` ERS preview)** against [TiDB `v8.5 LTS`](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md) and [CockroachDB `25.2`–`26.1`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md) for horizontal SQL sharding, observability, and automated primary failover.

## Key Takeaways

- **2025–2026 Milestones**: MySQL `8.4.6` default (`v23.0`, Nov 2025), sharded window-function pushdown + MySQL `CLONE` + OpenTelemetry/structured logging + Operator `v2.17.0` cluster/keyspace backup schedules (`v24.0`, Apr 2026), and GTID-filtered parallel relay-log apply + domination-count candidate sorting in `EmergencyReparentShard` (`v25` preview, Sep 2026) ([Vitess 23](https://vitess.io/blog/2025-11-04-announcing-vitess-23/), [Vitess 24](https://vitess.io/blog/2026-04-30-announcing-vitess-24/), [Hardening ERS in v25](https://vitess.io/blog/2026-09-23-hardening-emergency-reparent-shard/)).
- **Architectural Lesson**: Even if `super`/`fleet` stays on Postgres/SQLite, Vitess's stateless cell-local VTGate proxy model and partial-order GTID domination-count failover sorting are strong reference patterns.
- **Next Step**: Read [vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md](./vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md) for the full upgrade, observability, and ERS failure-mode analysis.
