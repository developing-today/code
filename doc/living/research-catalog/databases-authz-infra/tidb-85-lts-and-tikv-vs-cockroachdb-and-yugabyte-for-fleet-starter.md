# TiDB `v8.5 LTS` & TiKV vs. CockroachDB and YugabyteDB for `fleet` — Starter Draft

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick decision guide comparing TiDB `v8.5 LTS` (`v8.5.8`, Aug 2026) and standalone Rust **TiKV** against [CockroachDB](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md) and [YugabyteDB](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md) for `fleet` and `super`.

## Key Takeaways

- **Architecture**: Go SQL layer + CNCF Graduated Rust **TiKV** (Multi-Raft 256 MB Regions) + **TiFlash** columnar/vector engine (up to 16,383 dims) ([TiDB - Wikipedia](https://en.wikipedia.org/wiki/TiDB), [PingCAP AI App Guide](https://www.pingcap.com/playbook/idea-to-live-app-weekend-app-development-guide/)).
- **Operational Watchouts**: `WHERE` filters bypass TiDB's vector index (requiring post-KNN tenant filtering), and the May 2026 NCC Group audit flagged weak default inter-component TLS/auth plus pinned Rust/Go dependencies ([NCC Group TiDB Security Assessment](https://www.nccgroup.com/media/qetaerqm/ncc_group_pingcap_e022582_report_2026-06-25_v11.pdf)), prompting major `v8.5.8` PD/TiKV/SQL security fixes ([TiDB 8.5.8 Release Notes](https://docs.pingcap.com/tidb/stable/release-8.5.8/)).
- **Next Step**: See [tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md](./tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md) for the full security, TiCDC/BR failure-mode, and TiDB X breakdown.
