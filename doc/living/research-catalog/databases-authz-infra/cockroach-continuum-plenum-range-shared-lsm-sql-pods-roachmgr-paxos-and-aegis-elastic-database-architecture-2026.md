# Cockroach Continuum, Plenum Disaggregated Storage, RoachMgr & Aegis: Elastic Multi-Tenant Distributed SQL Architecture (2026)

- **Catalog lane:** Lane 4 — Databases, AuthZ & Infra
- **Status:** Active research entry (2026)
- **Last verified:** 2027-01-01
- **Tracking:** `Refs #20785`
- **Relevance to `developing-today/code`:** Evaluates Cockroach Labs' disaggregated-storage (`Plenum`), scale-to-zero `SQL Pod`, and `Paxos`-backed control-plane (`RoachMgr`) architecture against `Neon` Pageserver + CloudNativePG on Talos/R2, `Cloudflare Durable Objects`, `Turso`, and `Google Cloud Spanner` for multi-tenant `fleet`, `super`, and `launchpad` workloads—weighing its architectural merits against CockroachDB/Pebble's concurrent private-source transition.

## Executive Summary

On **September 15, 2026**—the same day Cockroach Labs moved CockroachDB and Pebble into private source repositories—the company introduced **Cockroach Continuum**, a full-stack elastic re-architecture of CockroachDB designed to consolidate thousands of isolated, bursty (especially agentic) databases onto shared physical hosts without per-tenant physical clusters:

1. **Cockroach Plenum (Disaggregated Storage & Range Shared LSM):** Replaces node-bound block storage (e.g., EBS) by implementing a disaggregated file interface beneath **Pebble**. Because Raft guarantees bit-identical range state across replicas, Plenum stores **one canonical set of immutable LSM files** on NVMe-backed blob servers (replicated across AZs, with **S3** as durability backstop and inter-AZ transit). New KV nodes receive metadata **hardlinks** to shared object IDs and fetch bytes on demand, eliminating range-shipping delays during scale-out.
2. **Multi-Tenant KV & Scale-to-Zero `SQL Pods`:** KV nodes become nearly stateless and partition keys by `/<tenant-id>/<table-id>/<index-id>/<key>` with **tenant-aware leaseholder placement**. Each Virtual Cluster runs `0` to `N` single-tenant **SQL Pods** (scaling to zero when idle) bound at startup to `SQLCodec` and authenticating to KV pods over **mTLS** with tenant-ID client certificates; KV rejects out-of-prefix requests.
3. **Noisy-Neighbor Isolation (`Slots`, `Tokens`, `Resource Manager`):** Combines **Slots** (direct waiter handoff for concurrency, avoiding centralized scheduling and protecting the Go scheduler) with **Tokens** (non-returned prepaid burst budgets for I/O, disk bandwidth, and tenant compute), plus **Resource Manager** per-Virtual-Cluster vCPU caps and **Resource Groups** for intra-cluster workload weighting.
4. **Control Plane (`RoachMgr`) & Hosted AI DBA (`Aegis`):** **RoachMgr** runs per-node agents using an **independent Paxos cluster** (separate failure domain from CockroachDB's Raft) plus a standalone `FleetManager` binary (powering Continuum cloud first, with self-hosted bare-metal planned before Kubernetes). **Aegis** is a read-only hosted AI DBA (built on Claude Managed Agents) that connects via an in-cluster WebSocket `Aegis Connector`, wakes a `Director` agent from a 10-second deterministic PromQL/SQL `Monitor`, and exposes a hosted **MCP endpoint**.
5. **Governance & Lock-In Boundary:** Continuum, Plenum, and RoachMgr are **proprietary, private-source** components (not open-source or source-available). While the technical patterns (Range Shared LSM, Slots+Tokens admission control, Raft/Paxos failure-domain separation) are strong reference designs, self-hosted `developing-today/code` estates cannot inspect, patch, or independently operate them.

## Architecture Breakdown

| Layer / Component | Mechanism & Failure-Domain Model | Operational & Architectural Trade-Off |
| --- | --- | --- |
| **Plenum (Disaggregated Storage)** | Implements Pebble's file interface over NVMe blob servers replicated across AZs + S3 durability/transit backstop; stateless controller (placement, locking, authz) backed by a small CockroachDB metadata cluster. | **Range Shared LSM** stores one canonical immutable SSTable set per range and mounts new KV nodes via metadata hardlinks (no range shipping). Enables future fast branching, snapshots, and offloaded `BACKUP`/compaction/stats, but adds a blob-server network hop and proprietary storage tier. |
| **KV Elasticity (Virtual Clusters)** | Key-prefix partitioning (`/<tenant-id>/<table-id>/<index-id>/<key>`) + tenant-aware leaseholder placement spreading noisy tenants across the physical fleet. | Decouples tenant identity from physical hardware while preserving serializable transactions and Raft consensus; relies on strict prefix enforcement at the KV boundary. |
| **SQL Pods** | Single-tenant CockroachDB SQL server processes (`0`–`N`, scale-to-zero) using `SQLCodec` + mTLS client certificates carrying `tenant-id`; supports separate-process RPC mode (Cloud Basic/Standard) or shared-process in-memory mode. | Full Postgres-compatible SQL per tenant without shared-schema `tenant_id` columns; scale-to-zero eliminates idle compute charges (vCPU-hour billing) at the cost of cold-start pod activation. |
| **Admission Control & Resource Manager** | **Slots** (direct handoff concurrency cap) + **Tokens** (prepaid burst budget for I/O/analytics/compute) + authoritative host compute budgets enforced by local rate limiters in SQL Pods. | End-to-end backpressure from saturated KV nodes slows SQL query issuance before overload cascades; Resource Groups add intra-cluster CPU-share weights. |
| **RoachMgr & FleetManager** | Per-node agents replicate config and elect a coordinator via **Paxos** (independent failure domain from CockroachDB's Raft); `FleetManager` provisions clusters, upgrades agents, and manages TLS certs. | Purpose-built alternative to general Kubernetes operators for bare-metal/private estates; not yet generally available for self-hosted deployments as of Sep 2026 (bare-metal planned first, K8s later). |
| **Aegis & Migration Assistant** | Read-only hosted AI DBA (Claude Managed Agents) via outbound WebSocket `Aegis Connector`, 10s deterministic PromQL/SQL `Monitor`, `Director` agent with persistent memories, hosted MCP endpoint; Migration Assistant pairs deterministic **MOLT** with LLM routine conversion. | Reduces estate DBA toil and integrates with external agents via MCP; hosted-only and requires outbound cluster telemetry/query execution through the connector. |

## Verified Facts vs. Vendor Claims

- **Verified architectural facts (from Cockroach Labs' primary engineering post):**
  - Plenum sits beneath Pebble's file interface, uses NVMe-backed blob servers across AZs with S3 backstop, a stateless controller with a small CockroachDB metadata cluster, and Range Shared LSM metadata hardlinks for KV nodes.
  - SQL Pods enforce single-tenant isolation via `SQLCodec` prefixing and mTLS client certificates carrying the tenant ID, checked at the KV boundary.
  - RoachMgr uses Paxos independently of CockroachDB's Raft; Aegis is read-only at launch, polls every 10 seconds via PromQL/SQL triggers, and exposes a hosted MCP endpoint.
  - Announced September 15, 2026—concurrent with CockroachDB and Pebble transitioning to private source repositories (public repos frozen as unmaintained snapshots; CSL license unchanged).
- **Vendor-reported figures (unverified independently):**
  - Cockroach Labs' internal `Mica` system (Claude + CockroachDB) generated `3,000+` employee applications in its first few months.
  - Plenum reduces storage costs by **more than 70%** relative to replicated EBS block storage.
  - Aegis design-partner examples: recommending a composite index that cut query latency from **`850 ms` to `12 ms`**, and classifying **76 tables** into `GLOBAL` / `REGIONAL BY ROW` / `REGIONAL BY TABLE` in **5 minutes**.

## Comparison Against `developing-today/code` Alternatives

| Dimension | Cockroach Continuum + Plenum | Neon Pageserver + CNPG (Talos/R2) | Cloudflare Durable Objects (SQLite) | Google Cloud Spanner |
| --- | --- | --- | --- | --- |
| **Storage disaggregation** | Range Shared LSM on NVMe blob servers + S3 backstop | WAL safekeepers + Pageserver + S3/R2 object storage | Edge SQLite + cold storage / 30d PITR | Colossus distributed filesystem |
| **Multi-tenant / scale-to-zero** | Virtual Clusters + scale-to-zero SQL Pods (vCPU-hr) | Branching/autoscaling compute to zero | Per-object isolated SQLite, instant scale-to-zero | Managed instances / granular compute units |
| **Consistency & SQL** | Distributed serializable Postgres-compatible SQL | Single-primary Postgres (branchable) | Single-actor serializable SQLite | Globally serializable TrueTime SQL + Graph |
| **Self-hosting & source visibility** | **Private source** (Sep 2026); `RoachMgr` self-hosted TBD | Open-source (Apache 2.0 / Postgres) | Proprietary Cloudflare edge runtime | Managed GCP (Spanner Omni preview/dev) |

## Concrete Relevance & Actionable Ideas for `developing-today/code`

1. **Adopt the architectural patterns, not the private-source lock-in:** For `fleet`, `super`, and `launchpad`, Continuum validates three patterns we can mirror on open infrastructure: (a) **disaggregated immutable storage** (e.g., Neon Pageserver / SlateDB / DuckLake on Cloudflare R2 rather than replicated block volumes for ephemeral dev/agent DBs), (b) **Slot + Token admission control** for multi-tenant Rust services (`fleet`/`id`), and (c) **failure-domain-separated control planes** (matching our Talos + externalized cluster orchestration posture).
2. **Database-per-PR / Database-per-Agent benchmark:** Continuum's core thesis—spinning up isolated databases per PR or agent workflow and scaling idle compute to zero—maps cleanly to **Cloudflare Durable Objects (SQLite)** for edge/launchpad agents and **Turso / Neon branching** for Postgres/SQLite CI environments without taking on CockroachDB's closed-source/CSL boundary.
3. **Read-Only MCP DBA Pattern (`Aegis`):** The deterministic 10-second PromQL/SQL `Monitor` → read-only reasoning agent → MCP endpoint pattern is directly replicable for self-hosted `fleet` / Talos / CloudNativePG clusters without sending cluster telemetry to a vendor-hosted service.

## Related Catalog Entries

- [CockroachDB & Pebble (Sep 2026) — Closed-Source Repo Transition, `v26.2.15` LTS, `v26.4.3`, and Exit-Path Audit](./cockroachdb-and-pebble-sep-2026-closed-source-repo-transition-v26215-lts-v2643-and-exit-path-audit-2026.md)
- [CockroachDB `v26.4.3` (Dec 2026) — Go 1.26.11, `CVE-97054`, Key-Size Guardrails, Global Table Buffering & Aegis MCP](./cockroachdb-v2643-dec-2026-go-12611-cve-97054-key-size-guardrails-global-table-buffering-and-aegis-mcp-2026.md)
- [CockroachDB `26.2` LTS, `26.4` GA, and Spanner Omni 2026 Refresh](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- [Neon Pageserver vs. CloudNativePG and LINSTOR for Branching Postgres on Talos and R2](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
- [Cloudflare Durable Objects (Dec 2026) — SQLite Cold Storage Export, 30d PITR & Container Root Caveats](./cloudflare-durable-objects-dec-2026-sqlite-cold-storage-export-30d-pitr-and-container-root-capability-caveats-for-launchpad-and-fleet-2026.md)
- [Multigres 0.1, OrioleDB & PgDog (2026) — Vitess-Style Postgres Sharding vs. CockroachDB & Spanner](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)

## Sources

- [Inside Cockroach Continuum: Elastic Database Architecture (Isaac Wong, Sep 15, 2026)](https://www.cockroachlabs.com/blog/continuum-architecture/)
- [CockroachDB Moves to Private Source Code Development (Peter Mattis, Sep 15, 2026)](https://www.cockroachlabs.com/blog/source-code-protection/)
- [What's New in CockroachDB `v26.4` (Oct–Dec 2026)](https://docs.cockroachlabs.com/docs/releases/v26.4)
- [Cockroach Labs Releases Overview (`v26.2` LTS & `v26.4` GA)](https://docs.cockroachlabs.com/docs/releases)
