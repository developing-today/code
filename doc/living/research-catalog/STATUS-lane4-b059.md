# Research Library Status Tracker — Lane 4 Batch `b059`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b059`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane4-b059`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `kuzu-archival-ladybugdb-vs-helixdb-slatedb-embedded-graph-2026` | Embedded Graph Databases, Columnar OLAP & Graph-Vector OLTP | `databases-authz-infra` | `r2` | `2026-12-24` | `2027-06-24` | `ladybugdb-vs-helixdb-embedded-graph-selection-for-atlas-starter`, `ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026`, `ladybugdb-wasm-and-lbug-rust-vs-falkordb-valkey-for-atlas-and-id` | `Refs #20785` | Post-Kuzu (archived Oct 10, 2025; Apple acqui-hire), LadybugDB leads columnar OLAP Cypher (multi-label nodes, Mar 2026 no-copy Arrow/DuckDB/Parquet, subgraph namespaces), while Apache-2.0 Rust HelixDB on SlateDB leads OLTP graph-vector-BM25 (`Client.embedded`/`embeddedReader`) but rejects `MERGE`/variable-length paths/DDL in `POST /v2/cypher` | HelixDB full openCypher roadmap; SlateDB-over-R2 p99 traversal benchmarks |
| `cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026` | Multi-Shard Distributed SQL Databases & Security Hardening | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `cockroachdb-264-rls-san-hardening-and-rpc-canary-starter`, `cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh`, `cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026` | `Refs #20785` | `v26.4.0` (Oct 26, 2026, Go 1.26.10) / `v26.4.3` (Dec 16, 2026) enables annual skip-level `.4` upgrades (`v26.4`→`v27.4`), previews `--use-new-rpc` replacing gRPC post-finalization, and closes `LEAKPROOF` UDF RLS bypass, SAN cert mapping gaps, and RLS stats/histogram leaks | `--use-new-rpc` GA timeline & production CPU delta benchmarks |
| `talos-114-sandboxd-image-factory-only-and-bottlerocket-tuf-2026` | Immutable Kubernetes OS, Secure Boot & Fleet Lifecycle Management | `databases-authz-infra` | `r2` | `2026-12-24` | `2027-06-24` | `talos-114-image-factory-lockdown-and-omni-floor-runbook-starter`, `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026`, `talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab` | `Refs #20785` | Talos `1.14` (`v1.14.4` Oct 16, 2026, K8s `1.33`–`1.37`) introduces `sandboxd`, Secure Boot `lockdown=integrity` default, Image Factory-only installers (`factory.talos.dev`), and Omni `v1.11.0+` startup version floor; contrasts with Bottlerocket TUF + Brupop + `fips` flavor | Talos `1.15.0` GA (Dec 27, 2026) verification; DRBD extension signing under `lockdown=integrity` |

## Starter Drafts Added in `lane4-b059`

- `ladybugdb-vs-helixdb-embedded-graph-selection-for-atlas-starter` (`r1`, refresh `2027-03-24`)
- `cockroachdb-264-rls-san-hardening-and-rpc-canary-starter` (`r1`, refresh `2027-03-24`)
- `talos-114-image-factory-lockdown-and-omni-floor-runbook-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane4-b060+`

- `surrealdb-305-to-40-lock-free-mvcc-and-cloudflare-earth-2026` (SurrealDB `3.0.5` → `4.0` lock-free MVCC & Cloudflare Earth edge storage)
- `falkordb-graphrag-and-auryn-multi-tenant-redis-graph-2026` (FalkorDB GraphRAG SDK & multi-tenant Redis/Valkey graph scaling)
- `sidero-agent-substrate-bare-metal-omni-2026` (Sidero bare-metal provisioning, PXE/iPXE & Omni host pools)
- `xcpng-83-lts-xo-610-and-drbd-storage-hardening-2026` (XCP-ng 8.3 LTS, Xen Orchestra 6.10 & XOSTOR/DRBD operational hardening)
