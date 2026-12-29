# Research Library Status — Lane 4 (Databases, AuthZ & Infra) — Batch 045

- **Batch ID**: `research-library-lane4-b045-v1`
- **Base Commit**: `1d0098dd81e86732e65271db213b85fb05c61055`
- **Date**: 2026-12-23
- **Tracking Refs**: `Refs #20785`
- **Catalog Overlap**: Verified zero duplicate slugs against `origin/main` across `databases-authz-infra/`, `infra-and-databases/`, and `software-tools/`.

## Entries Added in Batch 045

| Topic                                         | `r2` Deep Dive                                                                                                                                                                             | `r1` Starter Draft                                                                                                                                                                 | Primary Focus                                                                                                                                                                                                 |
| :-------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **TiDB `v8.5 LTS` (`v8.5.8`), TiKV & TiDB X** | [tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md](./databases-authz-infra/tidb-85-lts-tikv-tiflash-vector-search-tidb-x-and-ncc-group-audit-2026.md)             | [tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md](./databases-authz-infra/tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md)             | Multi-Raft Rust TiKV, TiFlash 16,383-dim vector search & post-filter caveat, TiDB X object-storage split, `v8.5.8` security/correctness fixes, and May 2026 NCC Group audit                                   |
| **Rook-Ceph `v1.20`–`v1.21.5` on Talos**      | [rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md](./databases-authz-infra/rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md) | [rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md](./databases-authz-infra/rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md) | Mandatory `msgr2`, Ceph Umbrella (`v21.2.1`), RBD QoS via `VolumeAttributesClass`, CRUSH-preserving OSD replacement, 7 GHSA fixes, `ceph-csi-operator v1.1.1`, and Talos Linux operations                     |
| **Vitess `v23`–`v24` & `v25` ERS Hardening**  | [vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md](./databases-authz-infra/vitess-23-to-25-mysql-84-sharded-window-pushdown-otel-and-ers-hardening-2026.md) | [vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md](./databases-authz-infra/vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md)             | MySQL `8.4.6` default, sharded window-function pushdown, MySQL `CLONE`, OTel/structured logging, Operator `v2.17.0` backup schedules, and `v25` `EmergencyReparentShard` GTID race + domination-count sorting |

## Next Batch Queue

- Next Lane 4 batch number: **`lane4-b046`**.
