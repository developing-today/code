# TiDB `v8.5 LTS` (`v8.5.8`), TiKV Rust Storage, TiFlash Vector Search, TiDB X & the May 2026 NCC Group Security Audit (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md](./tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md)
- **Related Program**: Research Library (`#20785`), `fleet` / `super` / `atlas` distributed data layer
- **Last Verified**: 2026-12-23

## 1. Executive Summary

TiDB is a cloud-native, MySQL 8.0-compatible distributed SQL (NewSQL) database written in Go (stateless SQL layer `tidb-server` and Placement Driver `PD`) paired with **TiKV**, a CNCF Graduated transactional key-value store written in Rust, and **TiFlash**, a columnar HTAP engine that also hosts TiDB's vector indexes ([TiDB - Wikipedia](https://en.wikipedia.org/wiki/TiDB), [PingCAP AI App Guide](https://www.pingcap.com/playbook/idea-to-live-app-weekend-app-development-guide/)).

The **`v8.5` Long-Term Support (LTS)** line—initially released December 19, 2024 with Community Edition support through December 19, 2028 and Enterprise Edition through December 19, 2030—reached **`v8.5.8`** on August 27, 2026 ([TiDB 8.5.8 Release Notes](https://docs.pingcap.com/tidb/stable/release-8.5.8/), [TiDB - Wikipedia](https://en.wikipedia.org/wiki/TiDB)), with `v8.5.9` security-scan follow-ups active in `tidb-dashboard` in late 2026 ([pingcap/tidb-dashboard issues](https://github.com/pingcap/tidb-dashboard/issues)). Meanwhile, in October 2025 PingCAP announced **TiDB X**, an architectural evolution using cloud object storage as the primary persistence layer while retaining Raft for strong consistency across caches and compute nodes ([PingCAP TiDB X Announcement](https://www.pingcap.com/press-release/pingcap-launches-tidb-x-new-ai-capabilities/)). Equally important for production adopters, PingCAP published a **May 2026 NCC Group security assessment** of TiDB `v8.5.2` highlighting default inter-component security posture and pinned Rust/Go dependency hygiene ([NCC Group TiDB Security Assessment](https://www.nccgroup.com/media/qetaerqm/ncc_group_pingcap_e022582_report_2026-06-25_v11.pdf)).

## 2. Architecture & Evolution

- **Range-Sharded Multi-Raft (`TiKV`)**: Tables are sharded into range-based **Regions** (~256 MB default) replicated via Raft groups, with TiDB coordinating two-phase commit (Percolator-derived) transactions using timestamps from **PD** (Placement Driver) ([TiDB - Wikipedia](https://en.wikipedia.org/wiki/TiDB), [TiDB PD/TSO Percolator notes](../software-tools/tidb-pd-tso-percolator-transactions.md)).
- **Real-Time HTAP & Vector Search (`TiFlash`)**: TiKV serves OLTP reads/writes while TiFlash serves columnar analytics and vector indexes supporting up to **16,383 dimensions** (available in TiDB Self-Managed `v8.4.0+` and TiDB Cloud Dedicated `v8.5.0+`) ([PingCAP AI App Guide](https://www.pingcap.com/playbook/idea-to-live-app-weekend-app-development-guide/)).
  - _Verified Constraint_: Adding a `WHERE` filter directly to a TiDB vector query prevents the vector index from being used; applications must run top-k KNN retrieval first and apply tenant/permission filters to the candidate set afterward ([PingCAP AI App Guide](https://www.pingcap.com/playbook/idea-to-live-app-weekend-app-development-guide/)).
- **TiDB X (Oct 2025)**: Separates compute from storage by making cloud object storage the primary persistence backbone with enforceable Request Unit (`RU/s`) limits, aimed at elastic SaaS and AI agent workloads ([PingCAP TiDB X Announcement](https://www.pingcap.com/press-release/pingcap-launches-tidb-x-new-ai-capabilities/)). _(Note: elasticity and "infinite" scale claims are vendor-stated and primarily targeted at TiDB Cloud / BYOC rather than bare-metal homelab TiKV.)_

## 3. Production Hardening & Real-World Failure Modes (`v8.5.8` & NCC Group Audit)

### 3.1 Security Hardening in `v8.5.8` (Aug 27, 2026)

Reading the full `v8.5.8` changelog ([TiDB 8.5.8 Release Notes](https://docs.pingcap.com/tidb/stable/release-8.5.8/)) reveals concrete multi-tenant and protocol-level edge cases that directly inform `fleet`/`super` threat models:

- **PD SSRF & Path-Traversal Fixes**: Hardened PD `/metric/query` and `/metric/query_range` against SSRF (`#11081`), restricted `pd-forwarded-host` outbound gRPC forwarding to the current PD leader's advertised client URLs (`#11070`), and blocked PD `GlobalConfig` gRPC APIs from accessing etcd keys outside their intended namespace (`#11079`).
- **SQL Protocol Memory & Auth Isolation**: Bounded `COM_STMT_SEND_LONG_DATA` memory accumulation to `max_allowed_packet` (`#69693`, `#70349`), patched `UNCOMPRESS()` untracked memory consumption (`#70198`), fixed inconsistent session state on `COM_CHANGE_USER` auth failure (`#69691`), and prevented non-privileged users from reading other users' attributes via `INFORMATION_SCHEMA.USER_ATTRIBUTES` (`#70277`).
- **TiKV Correctness & FIPS**: Fixed MVCC inconsistency when external SST ingestion races with foreground writes (`#19891`), fixed `ENABLE_FIPS=1` builds (`#19743`), eliminated a 5%–10% write regression when only background task resource control was enabled (`#19858`), and upgraded Rust dependencies (`#19931`).
- **TiCDC & BR Pitfalls**: Patched duplicate TiCDC dispatchers during maintainer failover (`#5083`, `#6069`), stale-capture downstream writes after losing etcd lease (`#5202`), out-of-order DML/DDL replay (`#5587`, `#5713`), and BR PITR duplicate keys on `AUTO_ID_CACHE=1` tables (`#69485`) plus stale GC safepoints (`#19832`).

### 3.2 May 2026 NCC Group Security Assessment (`v8.5.2`)

PingCAP commissioned NCC Group for a 45-day white-box review of TiDB `v8.5.2` (June–September 2025, report v1.1 published May 1, 2026) ([NCC Group TiDB Security Assessment](https://www.nccgroup.com/media/qetaerqm/ncc_group_pingcap_e022582_report_2026-06-25_v11.pdf)):

- **Weak Default Inter-Component Security**: Default inter-component communication lacked strict mutual authentication/encryption, and supporting services like Prometheus (`:9090`) were exposed on internal interfaces—reinforcing that self-hosted TiDB requires mTLS (e.g., SPIFFE/SPIRE or service mesh) rather than relying on network perimeter trust.
- **Pinned Dependency Debt**: `cargo-audit` and `govulncheck` flagged outdated/vulnerable crates and Go modules across `tikv/tikv` (e.g., `openssl 0.10.57`, `remove_dir_all 0.5.3`) and `pingcap/tidb-binlog`, which drove subsequent `v8.5.8` (`#19931`) and `v8.5.9` dependency remediation waves.

## 4. Relevance to `developing-today/code` (`fleet`, `super`, `atlas`)

- **Postgres vs. MySQL Protocol**: Unlike [CockroachDB `25.2`–`26.1`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md) and [YugabyteDB `2025.2`/`2026.1`](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md) (which speak PostgreSQL wire protocol), TiDB speaks MySQL 8.0 (though PingCAP began previewing a PostgreSQL-compatible TiDB Cloud Starter in 2026). For Rust/Go services standardized on Postgres/SQLite, TiDB is primarily compelling when you specifically want **TiKV** as a standalone Rust CNCF transactional KV layer or need MySQL-compatible HTAP (`TiFlash`).
- **Vector Post-Filtering Caveat**: Because TiDB's vector index does not combine with `WHERE` filters, multi-tenant RAG in `super` or `atlas` must carefully over-fetch `k` before applying tenant/ReBAC filters—a trade-off shared with naive post-filtering pipelines compared to filtered-HNSW engines.

## 5. Cross-References

- Starter draft: [tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md](./tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md)
- Related distributed SQL & KV studies:
  - [TiDB PD/TSO Percolator Transactions](../software-tools/tidb-pd-tso-percolator-transactions.md)
  - [CockroachDB `25.2`/`25.4 LTS` & `26.1`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [YugabyteDB `2025.2 LTS` & `2026.1 STS`](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md)
  - [FoundationDB `7.3`–`8.0`](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)
