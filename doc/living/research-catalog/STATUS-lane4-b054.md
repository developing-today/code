# Research Library Status — Lane 4 (`databases-authz-infra`) — Batch `b054`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Published At**: `2026-12-24T07:15:00Z`
- **Base Commit**: `99c7b72fb16b7d702836c784d4e6a78d459e94e6`
- **Bundle**: `research-library-lane4-b054-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `drbd-92-linstor-and-piraeus-operator-2026-refresh` | Replicated Block Storage | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026`, `xcp-ng-83-lts-and-xostor-2025-2026-refresh-...`, `piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **DRBD `9.2.20`/`9.3.4`–`9.3.5`** closed major bitmap lifetime panics, equal-UUID divergence, `WRITE_POSTPONE` data safety, and peer-payload kernel corruption using a new deterministic simulator; **LINSTOR `1.35.0`–`1.35.3`** added shared-pool & thick-LVM snapshots + `linstor-controller-ha-setup`; **Piraeus `v2.11+`** added auto TLS rotation, `maxConcurrentEvacuations`, NRI volume QoS, and snapshot-failover fix. | Confirm Talos `v1.15.0` Image Factory `drbd 9.3.5` extension & NRI plugin enablement for Linux `7.3.10`. |
| `kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026` | Orchestration & Infra | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `kubernetes-135-timbernetes-2025-2026-...`, `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026`, `kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Kubernetes `1.36`–`1.38`** stabilized fine-grained kubelet authz (`KEP #2862`), Resilient WatchCache (`KEP #4568`), DRA Prioritized List, and `kuberc` v1; promoted **full WAS core** (TAS, `CompositePodGroup`, gang scheduling), **HPA scale-to-zero** (`KEP #2021`), **Manifest-based admission** (`KEP #5793`), and DRA Partitionable Devices/Taints to Beta; added Alpha **DRA preemption**, OCI seccomp profiles, and per-Pod PID limits. | Test DRA GPU driver + HPA external-metric scale-to-zero on Talos `1.15`; verify `DRAPreemption` stability before production use. |
| `turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026` | Edge & Embedded Databases | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `rqlite-v9-to-v10-10-2-2025-2026-...`, `powersync-2025-2026-sqlite-first-sync-streams-...`, `turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Turso (`tursodatabase/turso`)** is a pure-Rust SQLite `3.50.4` rewrite with `BEGIN CONCURRENT` MVCC, `io_uring`, CDC, DBSP, Tantivy FTS, `vector32`/`vector64`, Wasm, and `tursodb --mcp`, but still lacks multi-process, multi-threading, triggers, views, savepoints, and `VACUUM`; **Cloudflare D1** now offers zero-extra-cost global read replication (6 regions + bookmark Sessions API) and 100k included DBs, bounded by a hard 10 GB per-DB cap and single-DO write concurrency. | Benchmark Turso Wasm bundle size & track triggers/views/multi-process milestones; benchmark D1 bookmark session latency. |

## Starter Drafts Added (`b054`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter` | Replicated Block Storage | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `drbd-92-linstor-and-piraeus-operator-2026-refresh` |
| `kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter` | Orchestration & Infra | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026` |
| `turso-rust-sqlite-vs-cloudflare-d1-for-id-and-launchpad-starter` | Edge & Embedded Databases | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `turso-limbo-rust-sqlite-and-cloudflare-d1-read-replication-2026` |

## Newly Queued Items for Lane 4 (`lane4-b055+`)

1. **`talos-director-and-talos-cupar-ai-2027-eval`** (`queued`, priority: high) — Track Sidero's Talos Director (Jan 2027 GA, eBPF micro-segmentation) and Talos Cupar AI stack vs. open-source Cozystack/Cilium alternatives.
2. **`authzed-spicedb-materialize-and-openfga-authzen-2026-refresh`** (`queued`, priority: high) — Deep-dive late-2026 SpiceDB Materialize, OpenFGA AuthZEN 1.0 interop, and Zanzibar ReBAC caching/pushdown patterns for Fleet & Super.
3. **`kueue-and-karpenter-capacitybuffers-for-ai-batch-scheduling-2026`** (`queued`, priority: medium) — Evaluate Kubernetes Kueue + Karpenter `CapacityBuffers` and PSI (Pressure Stall Information) contention telemetry for latency-sensitive inference vs. batch jobs.
4. **`cloudflare-durable-objects-sqlite-and-r2-sql-iceberg-2026`** (`queued`, priority: medium) — Evaluate per-DO SQLite storage + R2 Iceberg/SQL analytics as a complement to D1's 10 GB per-database ceiling.
