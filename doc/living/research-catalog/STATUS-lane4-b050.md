# Research Library Status — Lane 4 (`databases-authz-infra`), Batch 050

- **Batch ID**: `research-library-lane4-b050-v1`
- **Date**: `2026-12-23`
- **Base Commit**: `98890ab6c654647e6e5b946154f5511dba648607`
- **Tracking**: `Refs #20785`
- **Scope**: Databases, AuthZ & Infra (Secrets/PKI, K8s Virtualization on Talos/LINSTOR, Distributed Cache-Stores)

## Completed in Batch 050

| Artifact                                                                                                                                                                                                                                                               | Tier | Topic                                                                                                                                          |
| :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--- | :--------------------------------------------------------------------------------------------------------------------------------------------- |
| [`openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md`](./databases-authz-infra/openbao-24-to-273-2025-2026-declarative-self-init-namespaces-cel-policies-postgres-ha-and-valkey-plugin-2026.md)           | `r2` | OpenBao `v2.4`–`v2.7.3`: declarative self-init/audit, namespaces, CEL roles, PostgreSQL `FencingHABackend`, `database/valkey`                  |
| [`kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md`](./databases-authz-infra/kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)             | `r2` | KubeVirt `v1.5`–`v1.10.0`: multi-hypervisor HAL, Intel TDX, CBT backups, C monitor (~2 MiB), Talos + LINSTOR + Kube-OVN live migration         |
| [`microsoft-garnet-2025-2026-tsavorite-rumds-epsm-native-linux-storage-and-mit-cache-store-vs-valkey-dragonfly-2026.md`](./databases-authz-infra/microsoft-garnet-2025-2026-tsavorite-rumds-epsm-native-linux-storage-and-mit-cache-store-vs-valkey-dragonfly-2026.md) | `r2` | Microsoft Garnet `2025`–`2026`: Tsavorite RUMDS/EPSM/DOL, native Linux storage backend, MIT hybrid-tiering comparison vs. Valkey & DragonflyDB |
| [`starter-openbao-declarative-self-init-and-ha-secrets-on-kubernetes-2026.md`](./databases-authz-infra/starter-openbao-declarative-self-init-and-ha-secrets-on-kubernetes-2026.md)                                                                                     | `r1` | Starter: OpenBao declarative self-init & HA secrets on Kubernetes                                                                              |
| [`starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md`](./databases-authz-infra/starter-kubevirt-vm-live-migration-with-linstor-drbd-and-kube-ovn-on-talos-2026.md)                                                                     | `r1` | Starter: KubeVirt VM live migration with LINSTOR/DRBD & Kube-OVN on Talos                                                                      |
| [`starter-microsoft-garnet-hybrid-memory-ssd-cache-store-evaluation-2026.md`](./databases-authz-infra/starter-microsoft-garnet-hybrid-memory-ssd-cache-store-evaluation-2026.md)                                                                                       | `r1` | Starter: Microsoft Garnet hybrid memory+SSD cache-store evaluation                                                                             |

## Audit & Hygiene

- File-disjoint additive batch (7 new files, 0 modifications to existing files).
- Bidirectional `r2` <-> `r1` links and cross-links to existing Valkey, DragonflyDB, IncusOS/XCP-ng, Mayastor/LINSTOR, cert-manager, and SPIFFE/SPIRE catalog entries verified.
- `git diff --cached --check` clean; `git apply --check` clean against `98890ab6c654647e6e5b946154f5511dba648607`.

## Queued for Next Batch (`lane4-b051`)

1. **PowerSync vs. Zero (Rocicorp)**: Local-first Postgres sync engines (`2025`–`2026`) — comparison with ElectricSQL `v1.5+`.
2. **SpiceDB / AuthZed (`v1.4x`+) Zanzibar ReBAC Refresh**: Schema caveats, Watch API, Spanner/CockroachDB datastore tuning, and performance engineering.
3. **SurrealDB `2.x`/`3.x` or Neo4j / Memgraph**: Multi-model & native property-graph database architecture and operational tradeoffs.
