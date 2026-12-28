---
title: "GCP AlloyDB Omni 18.4 vs. CloudNativePG & Turso Selection Matrix for Fleet"
lane: "databases-authz-infra"
batch: "lane4-b065"
status: "r2"
date: "2026-12-25"
refs:
  - "#20785"
tags:
  - "gcp"
  - "alloydb-omni"
  - "cloudnativepg"
  - "turso"
  - "fleet"
---

# GCP AlloyDB Omni `18.4` vs. CloudNativePG & Turso Selection Matrix for `fleet`

## Executive Summary

Selecting between **GCP AlloyDB Omni `18.4.0`** (PostgreSQL 18 + TDE-integrated columnar engine + ScaNN + Web UI GA), **CloudNativePG `1.30`** (Apache-2.0 upstream PostgreSQL on Talos Linux), and **Turso** (MIT-licensed Rust SQLite with `vector32` + DBSP incremental views) for `Fleet` and `Atlas` comes down to **commercial licensing economics versus live HTAP/ScaNN acceleration**. Production AlloyDB Omni carries a **$40 per vCPU/month** subscription fee (counting primaries, standbys, and DR replicas—e.g., a 16-vCPU primary + two 16-vCPU standbys costs **$1,920/month or $23,040/year in software licenses alone**, before hardware). By contrast, **CloudNativePG `1.30` + `pgvector` + LINSTOR** and **Turso** carry **$0 software licensing** on owned homelab hardware.

**Recommendation for `Fleet` & `Atlas`**: Standardize self-hosted homelab production clusters on **CloudNativePG `1.30` + `pgvector`** (for relational/transactional workloads on Talos Linux) and **Turso** (for embedded/edge per-tenant SQLite + local-first state). Reserve **AlloyDB Omni `18.4.0` (Operator `>= 1.8.2`, ideally `1.9.0`)** strictly for free-tier evaluation or GCP-credit-funded HTAP/ScaNN benchmarks—never pay `$40/vCPU/month` on bare-metal homelab cores unless live transactional+columnar analytics and ScaNN recall demonstrably outperform CloudNativePG + DuckDB/pgvector by a decisive margin.

---

## Selection Matrix: AlloyDB Omni (`18.4`) vs. CloudNativePG (`1.30`) vs. Turso

| Dimension                 | GCP AlloyDB Omni (`18.4.0`, Op `1.8.2` / `1.9.0`)                                                             | CloudNativePG (`1.30`)                                                        | Turso (`v0.8` Rust SQLite)                                 |
| :------------------------ | :------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------- | :--------------------------------------------------------- |
| **Core Engine**           | Google-enhanced **PostgreSQL 18** + in-memory columnar engine + ultra-fast cache                              | Standard upstream **PostgreSQL** (`16`–`18`)                                  | Rust SQLite rewrite + DBSP incremental views + Tantivy FTS |
| **Vector Indexing**       | Built-in **ScaNN** vector index + AlloyDB AI                                                                  | `pgvector` (`0.8+` HNSW / IVFFlat)                                            | Native `vector32` / `vector64`                             |
| **HTAP Analytics**        | Native in-memory columnar store (`google_columnar_engine.enabled = on`) on live OLTP rows                     | Row-store OLTP (pair with DuckDB / Iceberg for heavy OLAP)                    | Embedded/edge OLTP + DBSP incremental materialized views   |
| **Encryption & Security** | **TDE GA** (covers columnar engine + cache), SELinux, Op `>= 1.8.2` patches `CVE-2026-54370`, `54369`, `6238` | OS/storage LUKS + LINSTOR encryption; `CVE-2026-44477` patched                | Page-level `experimental-encryption`                       |
| **Ops & Observability**   | **Web UI GA** (`>= 18.1.0`) with Query Insights & columnar inventory; K8s Operator & RPM orchestrator         | Native K8s CRDs (`Cluster`, `DatabaseRole`), Prometheus metrics, Talos-native | Zero-ops embedded library or Turso Cloud                   |
| **Production Licensing**  | **$40 / vCPU / month** (free evaluation; counts standbys/DR); 5-yr major / 1.5-yr minor / 1-yr op support     | **$0** (Apache 2.0 open source)                                               | **$0** core (MIT open source)                              |

---

## Architecture, Licensing Math & Security Floor

### 1. Commercial Cost Thresholds (Worked Example)

- **Evaluation**: AlloyDB Omni evaluation is free on developer/homelab hardware or GCP VMs, making side-by-side benchmarking against CloudNativePG and Turso zero-cost.
- **Production Subscription (`$40/vCPU/mo`)**: Purchased month-to-month in the Google Cloud Console Subscriptions page for all production instances:
  - Small HA cluster (4 vCPU primary + 1×4 vCPU standby = 8 vCPUs): **\$320/month (\$3,840/year)** license only.
  - Mid-sized HA cluster (16 vCPU primary + 2×16 vCPU standbys = 48 vCPUs): **\$1,920/month (\$23,040/year)** license only (adding a 16-vCPU DR cluster brings this to 64 vCPUs = **\$2,560/month**).
- **Storage Distinction**: Unlike managed Cloud AlloyDB (which runs on Google's disaggregated regional storage layer), **AlloyDB Omni runs on whatever local/SAN/LINSTOR storage you provide**, meaning HA durability and backup velocity still depend on your underlying Talos/LINSTOR/DRBD storage engineering.

### 2. Mandatory Security & Version Floor

- **Kubernetes Operator Floor**: Never deploy AlloyDB Omni Kubernetes Operator `< 1.8.2` (which patched `CVE-2026-54370`, `CVE-2026-54369`, and `CVE-2026-6238`). As of December 10, 2026, **Operator `1.9.0`** is the recommended release for `18.4.0`.
- **Legacy PG 15 `pgaudit` Leak**: If operating any legacy PG 15 Omni clusters with `pgaudit`, patch to `15.18.1` / Operator `1.6.4` to fix the audit-logger pipe file-descriptor leak that caused orphaned logger processes and OOM kills on restart.

### 3. Benchmark Protocol (`Fleet` / `Atlas` Queries)

When evaluating AlloyDB Omni `18.4.0` (free evaluation or GCP credits) against CloudNativePG `1.30` + `pgvector` and Turso:

1. **OLTP + Live Analytical Mix**: Measure P99 transactional write latency alongside concurrent aggregation queries with `google_columnar_engine.enabled = on` vs. CloudNativePG row-store + read replica.
2. **Vector Recall & QPS**: Compare AlloyDB Omni **ScaNN** recall@10 and memory footprint against `pgvector` HNSW on identical 768d/1536d embeddings and Turso `vector32` on single-tenant embedded shards.
3. **Failover & Backup**: Validate RPO/RTO on Talos Linux + LINSTOR under simulated node loss for both CloudNativePG `1.30` (lease failover) and AlloyDB Omni Operator `1.9.0`.

---

## Trade-Offs, Failure Modes & Operational Risks

| Risk                                   | Affected Engine                              | Mitigation                                                                                                                                |
| :------------------------------------- | :------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- |
| **License Sprawl on Standby/DR Cores** | AlloyDB Omni (`$40/vCPU/mo`)                 | Restrict Omni to free evaluation or GCP-credit cloud workloads; default homelab production to CloudNativePG `1.30`                        |
| **Columnar Engine RAM Contention**     | AlloyDB Omni                                 | Explicitly cap `google_columnar_engine` memory budget so columnar cache does not starve PostgreSQL `shared_buffers` or trigger cgroup OOM |
| **Single-Writer Bottleneck**           | Turso (SQLite)                               | Use Turso strictly for per-tenant / local-first / edge databases where each tenant owns an independent database file                      |
| **Operator Version Lag**               | AlloyDB Omni (`1-yr` operator minor support) | Track Google's 1-year operator lifecycle tightly; pin `>= 1.8.2` / `1.9.0` in GitOps manifests                                            |

---

## Cross-Platform, Wasm & Android Implications

- **Turso**: Unique advantage across the trio—compiles cleanly to Rust native (`x86_64`/`arm64`), Android (`16 KB` aligned), and browser `wasm32` for local-first `id` clients.
- **AlloyDB Omni & CloudNativePG**: Server-side Linux/Kubernetes (`amd64`/`arm64`) engines accessed by `id`, `Super`, and `Launchpad` clients strictly over API/backend layers.

---

## Epistemic Separation: Verified Facts vs. Vendor Claims vs. Speculation

### Verified Facts (Primary Documentation & Release Notes)

- AlloyDB Omni `18.3.0`–`18.4.0` (Sep–Oct 2026) ships PostgreSQL 18, TDE GA integrated with the columnar engine and ultra-fast cache, ScaNN vector index, SELinux support, Web UI GA (`>= 18.1.0`), and Kubernetes Operator `1.8.2` patching `CVE-2026-54370`, `CVE-2026-54369`, and `CVE-2026-6238` (plus Nov 5, 2026 Operator `1.6.4` `pgaudit` FD-leak fix) ([AlloyDB Omni Release Notes](https://docs.cloud.google.com/alloydb/omni/docs/release-notes)).
- Production AlloyDB Omni licensing is **$40 per vCPU/month** via Google Cloud Console Subscriptions (evaluation is free; Operator `1.9.0` recommended as of Dec 10, 2026; 5-year major, 1.5-year minor, 1-year operator minor support) ([Run AlloyDB Omni in Production](https://docs.cloud.google.com/alloydb/omni/containers/current/docs/run-alloydb-omni-production), [UpenGroup AlloyDB Omni 2026 Guide](https://upengroup.com/alloydb-omni/)).

### Vendor Claims

- Google Cloud documentation positions AlloyDB Omni's columnar engine and ScaNN vector index as delivering substantial analytical and vector-search speedups over standard PostgreSQL while maintaining PostgreSQL 18 compatibility ([AlloyDB Omni Release Notes](https://docs.cloud.google.com/alloydb/omni/docs/release-notes)).

### Speculation & Open Engineering Questions

- **Exact `Atlas` HTAP Break-Even Point**: Whether `Atlas`'s analytical query volume grows large enough to justify AlloyDB Omni's `$40/vCPU/mo` license over CloudNativePG `1.30` + DuckDB/Iceberg read replicas remains to be measured on real `Atlas` telemetry.

---

## Relevance to `id`, Roc, Launchpad, Super & Fleet

- **Fleet**: Default homelab Talos PostgreSQL clusters to **CloudNativePG `1.30` + `pgvector` + LINSTOR** (`$0` license); use GCP credits to benchmark AlloyDB Omni `18.4.0` (Operator `1.9.0`) on GKE before any commercial commitment.
- **`id` & Launchpad**: Use **Turso** for embedded, per-tenant, and local-first SQLite state on desktop/mobile/edge workers.
- **Super**: Uses CloudNativePG `1.30` for core relational state and CockroachDB `26.4` only if active-active multi-region write survival is required.
- **Roc**: No direct database engine dependency; backend leaderboards/replays talk to Fleet's chosen Postgres/Turso API layer.

---

## Bidirectional Cross-Links

- [GCP AlloyDB Omni (`18.3`–`18.4`, Operator `1.8.2`, Web UI GA) vs. Turso & CockroachDB (2026)](./gcp-alloydb-omni-184-operator-182-vs-turso-and-cockroachdb-2026.md)
- [CloudNativePG `1.28`–`1.30` (2025–2026): Lease Failover, Image Catalog, Extensions, `DatabaseRole` CRD & `CVE-2026-44477`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- [CloudNativePG `1.30` with `pgvector` & LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)
- [CockroachDB `26.4`: Skip-Level Upgrades, Custom RPC & RLS/SAN Hardening (2026)](./cockroachdb-264-skip-level-upgrades-custom-rpc-and-rls-san-hardening-2026.md)

## Primary Citations

- [Google Cloud Documentation — AlloyDB Omni Release Notes (`18.3`–`18.4`, Operator `1.8.2`, Web UI GA)](https://docs.cloud.google.com/alloydb/omni/docs/release-notes)
- [Google Cloud Documentation — Run AlloyDB Omni in a Production Environment (`$40/vCPU/mo` Subscription)](https://docs.cloud.google.com/alloydb/omni/containers/current/docs/run-alloydb-omni-production)
- [UpenGroup — AlloyDB Omni in 2026: Install, Licensing, HA & Support Lifecycle (Dec 10, 2026)](https://upengroup.com/alloydb-omni/)
