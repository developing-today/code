# Research Library Status — Lane 4 (`databases-authz-infra`) — Batch `b055`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Published At**: `2026-12-24T08:08:00Z`
- **Base Commit**: `3cff08b466cab3167dc1d8e972aa448625277872`
- **Bundle**: `research-library-lane4-b055-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b055`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `authzed-spicedb-materialize-and-openfga-authzen-2026-refresh` | Authorization (ReBAC) | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `spicedb-v146-to-v156-...`, `openfga-cncf-incubating-...`, `spicedb-1562-hygiene-and-openfga-authzen-gap-audit-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **SpiceDB `v1.56.2`** fixed a CLI-arg trace credential leak, CockroachDB memory growth, and schema caching while **AuthZed Materialize** hit GA on AuthZed Dedicated; **OpenFGA AuthZEN 1.0** (`--experimentals=authzen`) enables gateway interop but lacks pagination, contextual tuples, `signed_metadata`, and strict action-only filtering. | Track self-hosted SpiceDB distributed query planner graduation and OpenFGA AuthZEN pagination support. |
| `kueue-karpenter-capacitybuffers-and-psi-contention-2026` | Kubernetes & Scheduling | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `kubernetes-135-timbernetes-...`, `talos-linux-115-hypervisor-...`, `psi-contention-dashboards-and-kueue-capacitybuffers-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Kueue `v0.21` + Karpenter `v1.14`** add alpha `CapacityBuffers` (`KEP-5133`) for capacity-aware GPU job admission; **Kubelet PSI metrics** are GA since `v1.36` at negligible overhead (`<= 0.1` cores), exposing runnable-queue contention (`69%–99.8%` pressure) hidden by `kubectl top`. | Validate PSI scrape on Talos `v1.15`; wait for capped `CapacityBuffers` & ready-node status in Beta. |
| `cloudflare-durable-objects-sqlite-and-r2-iceberg-2026` | Edge Storage & Lakehouse | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `rqlite-v9-to-v10-10-2-...`, `do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **SQLite Durable Objects** (GA, 10 GB/object, unlimited account storage on Paid) + WebSocket Hibernation (\$12.50 vs. \$412.50/mo) pair cleanly with **R2 Data Catalog** (Iceberg REST catalog, DuckDB/Spark/R2 SQL) and **R2 SQL** (\$2.50/TB scanned) for zero-egress OLTP + analytics. | Test DuckDB -> R2 Data Catalog REST reads and benchmark hibernating DO sync rooms. |

## Starter Drafts Added (`b055`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `spicedb-1562-hygiene-and-openfga-authzen-gap-audit-starter` | Authorization (ReBAC) | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `authzed-spicedb-materialize-and-openfga-authzen-2026-refresh` |
| `psi-contention-dashboards-and-kueue-capacitybuffers-starter` | Kubernetes & Scheduling | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `kueue-karpenter-capacitybuffers-and-psi-contention-2026` |
| `do-sqlite-and-r2-iceberg-tiering-for-launchpad-and-fleet-starter` | Edge Storage & Lakehouse | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `cloudflare-durable-objects-sqlite-and-r2-iceberg-2026` |

## Newly Queued Items for Lane 4 (`lane4-b056+`)

1. **`talos-director-and-talos-cupar-ai-2027-eval`** (`queued`, priority: high) — Track Sidero's Talos Director (Jan 2027 GA, eBPF micro-segmentation) and Talos Cupar AI stack vs. open-source Cozystack/Cilium alternatives.
2. **`comfyui-desktop-and-comfy-cli-late-2026-refresh`** (`queued`, priority: high) — Refresh Comfy stack exact naming/variants (ComfyUI, ComfyUI Desktop, `comfy-cli`, ComfyUI Manager, MCP/headless GPU workers on Kubernetes/Talos).
3. **`xcp-ng-83-lts-and-xen-orchestra-late-2026-refresh`** (`queued`, priority: medium) — Refresh XCP-ng 8.3 LTS, XO 6 / XO Lite, and XOSTOR DRBD `9.3.5` stability vs. Talos `1.15` Hypervisor and IncusOS.
4. **`ducklake-and-apache-iceberg-v3-open-table-formats-2026`** (`queued`, priority: medium) — Compare DuckLake vs. Apache Iceberg v3 (deletion vectors, variant types) for homelab and R2 analytical storage.
