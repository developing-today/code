# Vitess `v23.0`–`v24.0` & `v25.0` Preview (2025–2026): MySQL 8.4 Defaults, Sharded Window Function Pushdown, OpenTelemetry Migration, and `EmergencyReparentShard` Hardening (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md](./vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md)
- **Related Program**: Research Library (`#20785`), multi-shard distributed database comparison
- **Last Verified**: 2026-12-23

## 1. Executive Summary

**Vitess** (CNCF Graduated, written in Go) scales MySQL horizontally via stateless **VTGate** query routers, per-MySQL **VTTablet** sidecars, **VReplication** (for live `MoveTables`, `Reshard`, and `VStream` CDC), and **VTOrc** automated failover ([VTGate Docs](https://vitess.io/docs/25.0/concepts/vtgate/), [Vitess Blog](https://vitess.io/blog/)). Unlike ground-up NewSQL engines (CockroachDB, TiDB, YugabyteDB) that replace the storage engine with Raft-backed KV, Vitess keeps stock InnoDB/MySQL beneath each shard and layers sharding, connection pooling, and orchestration on top.

Across **`v22.0`** (April 29, 2025), **`v23.0.0`** (November 4, 2025), **`v24.0.0`** (April 30, 2026, paired with Vitess Kubernetes Operator `v2.17.0`), and the **`v25.0`** development cycle (September 2026), Vitess shifted its default backend to **MySQL 8.4.6**, added **sharded window function pushdown** and native **MySQL `CLONE`** replica provisioning, replaced legacy `glog`/OpenTracing with **structured logging and OpenTelemetry (OTLP/gRPC)**, and fundamentally hardened **`EmergencyReparentShard` (ERS)** failover against lagging or divergent GTID replicas ([Vitess 23 Announcement](https://vitess.io/blog/2025-11-04-announcing-vitess-23/), [Vitess 24 Announcement](https://vitess.io/blog/2026-04-30-announcing-vitess-24/), [Hardening ERS in v25](https://vitess.io/blog/2026-09-23-hardening-emergency-reparent-shard/)).

## 2. Release Timeline (`v23.0` → `v24.0` → `v25.0` Dev)

| Release | Date | Architectural & Operational Changes | Primary Source |
| :--- | :--- | :--- | :--- |
| **`v23.0.0`** | 2025-11-04 | Bumped default `vitess/lite` and VTGate advertised MySQL version from `8.0.40` to **`8.4.6`** (`#18569`, `#18568`) and defaulted managed MySQL auth to `caching-sha2-password` (`#18403`). Added VTGate `TransactionsProcessed` (`#18408`) and VTOrc `SkippedRecoveries` (`#18405`) metrics; dynamic VTOrc control of ERS recoveries (`#18410`); hardened `--consul_auth_static_file` (`#18409`). **Operator 8.0→8.4 Upgrade Rule**: must set `innodb_fast_shutdown=0` in `extra.cnf`, wait for healthy pods, switch to `v23.0.0`, then remove `innodb_fast_shutdown=0`. | [Announcing Vitess 23.0.0](https://vitess.io/blog/2025-11-04-announcing-vitess-23/) |
| **`v24.0.0`** + Operator `v2.17.0` | 2026-04-30 | **Sharded window function pushdown** executes eligible analytical window queries in parallel per shard. Faster replica provisioning via native **MySQL `CLONE`**. **Structured logging** (`--log-level`, `--log-format=text`; `glog` deprecated, removed in `v25`) and **OpenTelemetry (`--tracer opentelemetry`, OTLP/gRPC)** replacing deprecated `opentracing-jaeger`/`opentracing-datadog`. Operator `v2.17.0` added **cluster- and keyspace-level backup schedules** and shared binary-log directory for PITR. Security hardening: `MANIFEST`-based external decompressor ignored unless `--external-decompressor-use-manifest` is explicitly set. | [Announcing Vitess 24](https://vitess.io/blog/2026-04-30-announcing-vitess-24/) |
| **`v25.0` (Dev)** | Sep 2026 (preview) | **Hardened `EmergencyReparentShard` (ERS)** (`PR #20578`): filters relay-log apply by received GTIDs and races relay-log apply in parallel across leading-history replicas so a lagging/stalled tablet cannot time out failover; fixes non-transitive GTID candidate sorting when a divergent split-brain tablet is present (using domination counts shared by ERS and `PlannedReparentShard`). | [Hardening EmergencyReparentShard in v25](https://vitess.io/blog/2026-09-23-hardening-emergency-reparent-shard/) |

## 3. Deep Dive: `EmergencyReparentShard` (ERS) Failure Modes & `v25` Fixes

Unplanned primary failure in a sharded MySQL topology is historically one of the riskiest moments in Vitess operations. The September 2026 ERS engineering analysis ([Hardening EmergencyReparentShard in v25](https://vitess.io/blog/2026-09-23-hardening-emergency-reparent-shard/)) highlights two subtle failure modes and how `v25` resolves them:

1. **Lagging-Tablet Timeout Amplification**: Prior to `v25`, ERS waited for all reachable tablets to apply relay logs before finalizing election—meaning a single lagging or disk-stalled replica that had *no chance* of winning could still cause ERS to time out and prolong write unavailability. In `v25`, ERS freezes replication receivers, inspects received MySQL GTIDs to identify the leading group up front (`PR #20578`), skips lagging tablets during the initial apply phase, and races relay-log apply in parallel among leading peers. *(Limitation: requires MySQL GTIDs; file-position replication and MariaDB retain wait-for-all behavior.)*
2. **Non-Transitive GTID Sorting Under Split-Brain**: Because GTID sets form a partial order rather than a total order, a divergent candidate `C` (`p:1-2,c:1`) could previously disrupt pairwise comparison between `A` (`p:1-2,a:1-2`) and `B` (`p:1-2,a:1`), causing `B` to rank ahead of `A`. `v25` switches to domination-count sorting (`A` and `C` dominated by `0` candidates, `B` dominated by `1`), restoring consistent ordering across both ERS and `PlannedReparentShard` while still requiring explicit operator intent to choose between true split-brain branches.

## 4. Trade-Offs vs. TiDB, CockroachDB & CloudNativePG

- **Vitess vs. TiDB (`v8.5 LTS`)**: Both target MySQL compatibility at horizontal scale. Vitess keeps battle-tested InnoDB on each shard and shines when migrating an existing MySQL fleet incrementally via `MoveTables`/`Reshard`, whereas [TiDB `v8.5 LTS`](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md) provides automatic Raft-based range sharding, built-in distributed 2PC across shards without manual VSchema design, and integrated TiFlash HTAP/vector search.
- **Vitess vs. Postgres Ecosystem**: For `developing-today/code` services already aligned on Postgres/SQLite/Cloudflare D1 (see [CloudNativePG `1.28`–`1.30`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) and [CockroachDB `25.2`–`26.1`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)), Vitess's MySQL dependency makes it a non-default choice—but its **VSchema routing**, **stateless VTGate cell-aware proxy model**, and **`v25` domination-count failover sorting** are directly transferable patterns for any multi-shard primary-replica orchestration layer in `fleet`.

## 5. Cross-References

- Starter draft: [vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md](./vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md)
- Related distributed SQL studies:
  - [TiDB `v8.5 LTS`, TiKV, TiFlash Vector Search & NCC Group Audit](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md)
  - [CockroachDB `25.2`/`25.4 LTS` & `26.1`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [CloudNativePG `1.28`–`1.30`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
