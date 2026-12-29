# CockroachDB Multi-Region Architecture: Pebble KV, Table Localities & Survival Goals

- **Status**: Deep Research
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`b010`)
- **Last Verified**: 2026-12-21
- **Related Issues**: `#20785`
- **Related Catalog Entries**:
  - [Graph Sharding (`1M -> 10M -> 100M -> 1B+`)](../topics-concepts/graph-sharding-100m-to-1b.md)
  - [Google Zanzibar: Zookies, Leopard Index & the New Enemy Problem](../topics-concepts/google-zanzibar-zookie-leopard-new-enemy.md)
  - [Talos Linux: Immutable mTLS gRPC Kubernetes OS](talos-linux-immutable-mtls-grpc-security.md)
  - [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Overview

**CockroachDB** maps PostgreSQL-wire SQL onto a sorted, Raft-replicated key-value store backed by **Pebble** (a Go-native LSM-tree storage engine inspired by RocksDB). Its defining operational abstraction for globally distributed systems is the orthogonal pairing of **Survival Goals** (fault-tolerance radius) and **Table Localities** (per-table or per-row read/write latency and data-residency placement).

## Survival Goals vs. Table Localities

### 1. Survival Goals

- **`SURVIVE ZONE FAILURE` (Default)**: Places voting replicas across availability zones within a region so single-region writes stay low-latency while surviving any single AZ outage.
- **`SURVIVE REGION FAILURE`**: Requires at least **three database regions** and spreads Raft voting quorums across regions so the cluster survives an entire regional outage—at the cost of higher cross-region write latency because every write must reach a quorum in at least one additional region.

### 2. Table Locality Modes

| Locality Mode           | Placement & Read/Write Behavior                                                                                                                                                             | Best Fit                                                                     |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| **`REGIONAL BY TABLE`** | Entire table is homed in one primary region; fast local reads/writes in that region, fast stale follower reads elsewhere.                                                                   | Single-region services or regionally segregated catalogs.                    |
| **`REGIONAL BY ROW`**   | Implicitly partitions each row by a hidden/managed `crdb_region` key prefix in Pebble; fast consistent reads/writes in each row's home region and locality-optimized search across regions. | Multi-region user/tenant data with GDPR/data-domiciling requirements.        |
| **`GLOBAL`**            | Optimized for low-latency non-blocking reads from _any_ region via non-blocking transactions at the expense of higher-latency writes across regions.                                        | Read-mostly reference/config tables (e.g., feature flags, catalog metadata). |

## Under the Hood of `REGIONAL BY ROW`

- **Implicit Partitioning**: CockroachDB prepends `crdb_region` to the Pebble KV key without forcing application schemas to abandon logical primary keys.
- **Uniqueness Check Overhead**: Because a logical `UNIQUE` index spans all regional partitions, enforcing global uniqueness on non-UUID columns triggers cross-region checks unless you either (a) use `DEFAULT gen_random_uuid()`, (b) scope uniqueness per region (`UNIQUE (crdb_region, col)`), or (c) derive `crdb_region` as a computed column from the primary key.
- **Strict Residency Guardrail (`enforce_home_region`)**: Optional session/query guard that refuses to widen a query into cross-region execution if the optimizer cannot guarantee home-region locality.
- **Failover Lease Control**: For `REGIONAL BY ROW` tables, configure per-partition failover regions via Zone Config Extensions rather than a single global secondary region so leases fail over to the geographically nearest surviving region.

## Trade-Offs, Failure Modes & Licensing

- **Licensing**: CockroachDB uses the **CockroachDB Software License** (restricting commercial self-managed production use without a license), unlike Apache-2.0 alternatives such as YugabyteDB or TiDB.
- **Write Latency Tax**: Combining `SURVIVE REGION FAILURE` with cross-region `UNIQUE` indexes or hot-key contention magnifies Raft consensus RTTs rapidly.

## Concrete Relevance to `developing-today/code`

- Directly informs multi-region data-domiciling (`security-fail-closed-jurisdictions.md`) and how `id` / Fleet / Launchpad partition regional tenant rows vs. global read-mostly catalog metadata without sacrificing fail-closed consistency.

## Verified References

- [How to Choose a Multi-Region Configuration — CockroachDB Docs](https://docs.cockroachlabs.com/docs/stable/choosing-a-multi-region-configuration)
- [Multi-Region Database Architecture: SQL, Placement & Locality (2026) — Cockroach Labs](https://www.cockroachlabs.com/blog/multi-region-database-architecture-sql-placement-locality/)
- [How We Built Row-Level Data Homing with `REGIONAL BY ROW` — Cockroach Labs](https://www.cockroachlabs.com/blog/regional-by-row/)
