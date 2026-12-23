# Research Library Status Tracker — Lane 4 (Databases, AuthZ & Infra), Batch 013

- **Lane**: `lane-4` (`databases-authz-infra`)
- **Series ID**: `research-library-lane4-b013-v1`
- **Base Commit**: `e5c1d2f2dbba1912a4d7bdcd6776b0994901ca66` (`origin/main`)
- **Updated At**: `2026-12-21T12:15:00Z`
- **Tracking Epic**: `#20785` (Research Library Programme)
- **Scope**: 100% file-disjoint from Lane 4 Batches 001–012 and Lanes 1, 2, 3.

## Completed & Starter-Draft Items (Batch 013)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
|---|---|---|---|---|---|---|---|---|---|
| `google-spanner-graph-iso-gql-39075-architecture` | `topics-concepts` | `lane-4` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [iso-gql-39075-graph-query-language](./protocols-standards/iso-gql-39075-graph-query-language.md), [id-graph-v1](./protocols-standards/id-graph-v1.md), [graph-sharding-100m-to-1b](./topics-concepts/graph-sharding-100m-to-1b.md) | `Refs #20785` | Spanner Graph implements ISO/IEC 9075-16:2023 (SQL/PGQ) & 39075:2024 (GQL) directly over interleaved relational tables and SQL views, eliminating ETL drift; validates `id-graph-v1` source-colocated composite keys in SQLite/Turso. | Need embedded GQL/SQL-PGQ parser comparison (DuckPGQ vs. custom CTE compiler). |
| `kubevirt-live-migration-talos-linstor-drbd` | `software-tools` | `lane-4` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [linstor-csi-rwx-dual-primary-kubevirt](./software-tools/linstor-csi-rwx-dual-primary-kubevirt.md), [security-fail-closed-jurisdictions](./crosscutting/security-fail-closed-jurisdictions.md) | `Refs #20785` | LINSTOR Operator v2.10.0 (May 2026) + Red Hat OpenShift Virtualization certification (Aug 2026) validate DRBD dual-primary RWX block live migration guarded by `vm.kubevirt.io/name`, paired with Kube-OVN IP/MAC preservation on Talos Linux (Cozystack). | Need benchmark of migration convergence under DRBD Protocol C on 10 GbE vs. 25 GbE. |
| `spicedb-materialize-leopard-precomputed-authz` | `software-tools` | `lane-4` | `deep-research-complete` | `2026-12-21` | `2027-03-21` | [authz-cdc-watch-streams-edge-projection](./topics-concepts/authz-cdc-watch-streams-edge-projection.md), [offline-sync-revalidation](./crosscutting/offline-sync-revalidation.md) | `Refs #20785` | AuthZed Materialize (GA Sep 2026) adapts Zanzibar Leopard into an Offline/Online Hydrator + Event Processor accelerating `Check`/`Lookup*` queries; excludes caveats/wildcards/`.all` on watched paths; self-hosted Fleet can mirror via `Watch` API → Turso/SQLite projection. | Need prototype throughput numbers for self-hosted `Watch`-to-SQLite projector. |
| `iso-gql-39075-graph-query-language` | `protocols-standards` | `lane-4` | `starter-draft` | `2026-12-21` | `2027-01-21` | [google-spanner-graph-iso-gql-39075-architecture](./topics-concepts/google-spanner-graph-iso-gql-39075-architecture.md) | `Refs #20785` | ISO/IEC 39075:2024 GQL + SQL/PGQ standardize open/closed property-graph pattern matching. | Needs deep dive into open-source GQL parsers and `id-graph-v1` query mapping. |
| `linstor-csi-rwx-dual-primary-kubevirt` | `software-tools` | `lane-4` | `starter-draft` | `2026-12-21` | `2027-01-21` | [kubevirt-live-migration-talos-linstor-drbd](./software-tools/kubevirt-live-migration-talos-linstor-drbd.md) | `Refs #20785` | LINSTOR CSI separates NFS RWX from label-guarded DRBD dual-primary block RWX for KubeVirt. | Needs exact Piraeus v2 `StorageClass` manifest and fencing tests on Talos. |
| `authz-cdc-watch-streams-edge-projection` | `topics-concepts` | `lane-4` | `starter-draft` | `2026-12-21` | `2027-01-21` | [spicedb-materialize-leopard-precomputed-authz](./software-tools/spicedb-materialize-leopard-precomputed-authz.md) | `Refs #20785` | Streaming SpiceDB permission sets into edge SQLite/D1 enables single-join filtered lists with watermark freshness checks. | Needs projector architecture and SQLite storage sizing per 1M tuples. |

## Recursively Queued Next Items (Lane 4 Backlog)

1. `iso-gql-39075-graph-query-language` — Promote starter draft to full deep research (DuckPGQ, SQL/PGQ, and `id-graph-v1` compilation).
2. `linstor-csi-rwx-dual-primary-kubevirt` — Promote starter draft to full deep research (Piraeus v2 `StorageClass`, DRBD quorum fencing, and Volume Group Snapshots).
3. `authz-cdc-watch-streams-edge-projection` — Promote starter draft to full deep research (self-hosted SpiceDB `Watch` → Turso/D1 edge projector).
4. `duckpgq-embedded-sql-pgq-analytics` — New queue item: DuckPGQ SQL/PGQ graph analytics over Parquet/Iceberg and Cloudflare R2.
