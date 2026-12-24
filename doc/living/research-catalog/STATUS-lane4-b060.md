# Research Library Status Tracker — Lane 4 Batch `b060`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b060`
- **Updated**: `2026-12-24`
- **Tracking**: `Refs #20785`

## Completed & Refreshed in `lane4-b060`

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / Tracking | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `xcpng-83-lts-dec-2026-xen-417-amd-idle-http-nbd-transfer-and-xostor-hardening-2026` | Bare-Metal Hypervisors, Xen, XOSTOR/LINSTOR & Homelab Infrastructure | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `xcpng-83-dec-2026-amd-and-xostor-upgrade-checklist-starter`, `xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026`, `xen-orchestra-6-to-610-rbac-vmk-live-mount-and-vates-hardening-2026` | `Refs #20785` | Oct & Dec 15, 2026 XCP-ng 8.3 LTS batches ship Xen `4.17.7-8` (stops AMD deep-idle cache flushes), overhaul `http-nbd-transfer` (removes 1s write delay & silent offset-0 corruption), fix `sm` SR health check & `/var/lib/linstor.d/db-backups`, speed storage migration 2–2.5x, and update Windows Guest Tools `9.2.385` + XO Lite `0.28.1` | XCP-ng next-gen (`9.x`) roadmap; Threadripper Xen vs. KVM/Talos GPU passthrough latency |
| `surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026` | Multi-Model Graph/Vector Databases, ISO GQL & Multi-Tenant Security | `databases-authz-infra` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter`, `surrealdb-30-to-40-2026-reworked-graph-engine-pgwire-surrealism-rust-wasm-extensions-surrealkv-and-correctness-tradeoffs-2026`, `surrealkv-and-surrealism-wasm-extension-audit-for-atlas` | `Refs #20785` | SurrealDB `3.1`–`3.3.4` adds `LIGHTWEIGHT`/`INLINE` adjacency graph storage, default ISO GQL, stateless MCP (`2026-07-28`), automatic data migrations, TiKV ~1000x MVCC GC fix, and patches Critical cross-tenant advisories (`GHSA-vx2p-7hhm-wv62`, `GHSA-2v9j-645m-pcrq`, `GHSA-w5v9-jc5f-5rmc`) | SurrealDB `4.0` & Cloudflare Earth GA architecture; `INLINE EDGES` supernode write-amp threshold |
| `sidero-omni-bare-metal-providers-and-agent-substrate-gvisor-on-talos-114-2026` | Bare-Metal Kubernetes Provisioning, Sandboxed AI Agents & Talos/Omni Operations | `databases-authz-infra` | `r2` | `2026-12-24` | `2027-06-24` | `agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter`, `sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026`, `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026` | `Refs #20785` | Omni Bare-Metal Providers manage IPMI/Redfish/PXE without CAPI; Omni `1.14` adds `TrustedRootsConfig` private CAs & RAID/LVM/multipath UI; Agent Substrate `v1.0.0` runs gVisor suspend/resume AI agents on Talos `1.14+` using userns, proxy ARP/NDP + `gc_thresh` & `KubeServiceAccountConfig` OIDC issuer patches | Agent Substrate snapshot storage sizing on LINSTOR/DRBD vs. local NVMe |

## Starter Drafts Added in `lane4-b060`

- `xcpng-83-dec-2026-amd-and-xostor-upgrade-checklist-starter` (`r1`, refresh `2027-03-24`)
- `surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter` (`r1`, refresh `2027-03-24`)
- `agent-substrate-gvisor-sysctls-and-omni-template-for-homelab-starter` (`r1`, refresh `2027-03-24`)

## Queued for `lane4-b061+`

- `falkordb-graphrag-and-auryn-multi-tenant-redis-graph-2026` (FalkorDB GraphRAG SDK & multi-tenant Redis/Valkey graph scaling)
- `google-cloud-spanner-graph-vector-knn-and-dual-region-2026` (Spanner Graph vector KNN search, late-2026 executor updates & ReBAC schema patterns)
- `openfga-1x-modular-models-and-authzen-interop-2026` (OpenFGA modular authorization models, AuthZEN 1.0 interop & SpiceDB parity audit)
- `kubernetes-135-136-in-place-pod-resize-and-dra-gpu-sharing-2026` (Kubernetes 1.35–1.36 Dynamic Resource Allocation for homelab GPUs & in-place pod vertical scaling)
