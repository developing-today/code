# Research Library Status — Lane 4 (`databases-authz-infra`) — Batch `b053`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b053`
- **Published At**: `2026-12-24T06:00:00Z`
- **Base Commit**: `31132d81f691db40ec9e92ca97c337bb906d3775`
- **Bundle**: `research-library-lane4-b053-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh` | Distributed SQL | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `cockroachdb-252-254-lts-and-261-2025-2026-...`, `google-cloud-spanner-graph-iso-gql-2025-2026-...`, `spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | CockroachDB `v26.4` GA adds default ML-KEM hybrid TLS 1.3 (`X25519MLKEM768`), annual `.4` skip-level upgrades, statement triggers, and secondary-index TTL; Google launched self-managed **Spanner Omni** (`2026.r4-lts` GA / `2026.r5.2`, Helm `3.0.0`) with software-defined TrueTime and free Developer edition. | No independent bare-metal TPC-C benchmark yet for Spanner Omni vs. CockroachDB `v26.4`; Developer edition TLS/mTLS docs need build-level verification. |
| `ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026` | Graph Databases | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `surrealdb-30-to-40-2026-...`, `oxigraph-0513-rust-rdf-12-...`, `valkey-81-to-922-2025-2026-...`, `ladybugdb-wasm-and-lbug-rust-vs-falkordb-valkey-for-atlas-and-id` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **LadybugDB `v0.24.0`** (MIT C++ KuzuDB successor) adds ART indexing, multi-label nodes, open-type subgraphs, zero-copy Arrow/DuckDB/Parquet, and Wasm/Rust (`lbug`)/Android/iOS bindings; **FalkorDB `v6.2`–`v6.4.0`** shipped its Rust rewrite GA, switched default Docker to **Valkey 9.2+**, added **AGPLv3** dual licensing, and cut 1M-node Range index RAM 6x (20 MB vs. 123 MB) with MVCC concurrent read/write. | LadybugDB C++ untrusted-query hardening & benchmark regressions vs. Kuzu; FalkorDB Valkey persistence/failover validation for durable agent memory. |
| `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026` | Immutable OS & Infra | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `incus-78-and-incusos-2025-2026-...`, `kubevirt-v15-to-v110-2025-2026-...`, `cozystack-v031-to-v160-2025-2026-...`, `talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Talos `v1.15.0`** (Dec 23, 2026) adds native **Talos Hypervisor** (`VirtualMachineConfig`, KVM without K8s), **CRI-waits-for-TPM-lock** (`PCRLockStatus`), Linux `7.3.10`, K8s `1.38.0`; `1.14` added live config apply, `sandboxd`, RAID 1 boot, built-in BGP, and `ContainerConfig`. **Omni `1.15`** adds VM/Container views, beta config-contract upgrades, etcd CA rotation, FIPS 140-3, and **free Omni Hobby (<= 10 nodes / 2 users)** alongside MPL 2.0 commitment. | VFIO GPU passthrough & shared-storage live migration parity vs. KubeVirt/IncusOS; TPM-less disk-selector boot hang testing. |

## Starter Drafts Added (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super` | Distributed SQL | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh` |
| `ladybugdb-wasm-and-lbug-rust-vs-falkordb-valkey-for-atlas-and-id` | Graph Databases | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `ladybugdb-kuzu-successor-and-falkordb-62-rust-valkey-graph-2026` |
| `talos-115-hypervisor-and-omni-115-vs-incusos-and-kubevirt-for-homelab` | Immutable OS & Infra | `databases-authz-infra` | `r1` | `2026-12-24` | `2027-03-24` | `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026` |

## Newly Queued Items for Lane 4 (`lane4-b054+`)

1. **`drbd-92-linstor-130-and-piraeus-operator-2026-refresh`** (`queued`, priority: high) — Refresh DRBD 9.2 / LINSTOR / Piraeus Operator v2 on Linux 7.x / Talos `1.15` (including DRBD `drbd_bm_count_bits` kernel panic fixes from XCP-ng/XOSTOR `#12309` and NVMe-oF/ZFS thin-provisioning).
2. **`talos-director-and-talos-cupar-ai-2027-eval`** (`queued`, priority: medium) — Track Sidero's Talos Director (Jan 2027 GA, eBPF micro-segmentation) and Talos Cupar AI stack vs. open-source Cozystack/Cilium alternatives.
3. **`turso-limbo-libsql-mvcc-and-cloudflare-d1-2026-refresh`** (`queued`, priority: high) — Compare Turso/Limbo Rust SQLite rewrite, libSQL MVCC, and Cloudflare D1 read-replication/jurisdictions for `id`/Launchpad edge state.
4. **`kubernetes-138-cgo-free-kubelet-dra-and-gateway-api-2026`** (`queued`, priority: high) — Deep-dive Kubernetes `1.36`–`1.38` changes (cgo-free kubelet, Dynamic Resource Allocation for homelab GPUs, Gateway API post-Ingress-NGINX).
