# LINSTOR `1.35.0`–`1.35.3` & Piraeus Operator `2.11+` (Aug–Dec 2026): Shared LVM Pools (`sharedSpace` / `lvmlockd`), Thick LVM Snapshots, Automatic TLS Rotation, H2 `2.4.240`, and Shared-Pool Split-Brain Hardening for Talos Linux & XCP-ng XOSTOR

- **Catalog lane**: Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Status**: Living research note (producer-side static audit; `Refs #20785`)
- **Last verified**: 2026-12-30
- **Primary sources**:
  - [LINBIT Community — `linstor-server 1.35.0` Release Notes](https://forums.linbit.com/t/linstor-server-1-35-0-release/1262) (August 27, 2026) & [`1.35.0-rc.1` Release Notes](https://forums.linbit.com/t/linstor-server-1-35-0-rc-1-release/1256) (August 13, 2026)
  - [GitHub — `LINBIT/linstor-server` Releases](https://github.com/LINBIT/linstor-server/releases) (upgrade behavior changes, DRBD secret redaction, shared-pool node-ID/split-brain fixes, daily DB exports)
  - [GitHub — `piraeusdatastore/piraeus-operator` Releases](https://github.com/piraeusdatastore/piraeus-operator/releases) (`lvmPool.sharedSpace` / `externalLocking`, Satellite & Controller `internalTLS`/`apiTLS` auto-restart rotation, `drbd-reactor` metrics watchdog, LINSTOR `1.35.3` / CSI `1.13.2` / `kTLS-utils 1.5.0`)
  - [LINBIT Community — LINSTOR Operator `2.11.0`](https://forums.linbit.com/t/linstor-operator-2-11-0/1253) (August 4, 2026) & [KubeCon NA 2026 LINSTOR Development Roundup](https://linbit.com/blog/meet-linbit-at-kubecon-north-america-2026-a-linstor-in-kubernetes-development-roundup/) (September 4, 2026)
  - [XCP-ng Blog — October 2026 Updates #1 for XCP-ng 8.3 LTS](https://xcp-ng.org/blog/2026/10/05/october-2026-updates-1-for-xcp-ng-8-3-lts/) (October 5, 2026 — automatic LINSTOR DB backups on pool master + DRBD volume, missing VG SR fix)

---

## Executive Summary

Between August and late 2026, **`linstor-server` `1.35.0`–`1.35.3`** and the **Piraeus / LINSTOR Kubernetes Operator (`2.11+`)** closed a long list of production-critical operational gaps around **shared-storage LVM pools, TLS certificate lifecycle, embedded database durability, secret hygiene, and DRBD split-brain edge cases**:

1. **Shared LVM Storage Pools (`lvmPool.sharedSpace` + `lvmPool.externalLocking` / `lvmlockd`)**: LINSTOR `1.35.x` and Piraeus Operator now treat shared-storage pools with external lock managers (`lvmlockd`) as first-class shared pools where **only one copy is active at a time**, snapshots are registered once across every node holding a copy of the shared data, and simultaneous satellite startups no longer corrupt shared VG metadata.
2. **Critical Shared-Pool Split-Brain & Node-ID Collision Fixes**: Fixed a severe bug where deleting an `INACTIVE` copy of a shared-pool resource ran `del-peer` / `forget-peer` for the DRBD node ID still used by the `ACTIVE` copy — dropping peer connections, resetting bitmaps, and risking split-brain while a Primary was actively writing. Also fixed `toggle-disk` half-application and `DRBD_DELETE` / `INACTIVATING` stuck states across controller restarts.
3. **Thick LVM (`LVM`) Snapshots**: `linstor-server 1.35.0` added native snapshot create, delete, restore-to-new-resource, and rollback for thick LVM pools (with two hard LVM caveats: each snapshot reserves 100% of the origin's size, volumes with thick snapshots cannot be resized, and backup shipping remains unsupported).
4. **Automatic Satellite & Controller TLS Rotation + Security Hardening**: Piraeus Operator now automatically restarts Satellite (`internalTLS`) and Controller (`internalTLS` / `apiTLS`) containers when rotated TLS certificates land (paired with `kTLS-utils 1.5.0`), `linstor-server` redacts DRBD shared secrets from failed `drbdadm adjust` ErrorReports, token authentication now **fails closed** if no valid tokens remain (requiring explicit `linstor-config disable-token-auth`), and `[http] enabled = false` no longer kills HTTPS.
5. **Embedded H2 `1.4.197` -> `2.4.240` + Automatic Daily DB Exports**: Replaced the ancient H2 `1.4.197` engine with `2.4.240` (with downgrade-guard refusal if a newer LINSTOR already migrated the schema), added built-in daily controller DB exports (default `04:00`, keeping 7 exports in `/var/lib/linstor`), and aligned with XCP-ng 8.3 LTS's October 2026 automatic LINSTOR DB backups onto both the pool master and the DRBD metadata volume.

---

## 1. Shared LVM Pools (`sharedSpace` / `lvmlockd`) & Split-Brain Hardening

Traditionally, LINSTOR assumed local node-private LVM/ZFS pools replicated over DRBD. When operators layered LINSTOR over shared SAN/NVMe-oF/iSCSI LUNs (or hybrid shared-LVM + DRBD topologies), several subtle failure modes occurred. `linstor-server 1.35.0`–`1.35.3` and Piraeus Operator address them directly:

| Failure Mode (Pre-`1.35`)                                                  | Root Cause                                                                                                                                        | `1.35.x` + Piraeus Operator Fix                                                                                                                                                   |
| :------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Shared VG metadata corruption on simultaneous boot**                     | Satellites probed block-device properties by creating a temporary LV (an unserialized VG metadata write).                                         | Satellites now read block-device properties directly from the pool's physical volume (PV) without writing a temporary LV.                                                         |
| **Split-brain on deleting an `INACTIVE` shared copy**                      | Deleting an `INACTIVE` copy ran `del-peer`/`forget-peer` against the shared DRBD node ID still used by the `ACTIVE` Primary.                      | Satellite skips peer removal when the node ID is still held by the active copy; controller counts shared copies as one peer slot and prevents node-ID collisions.                 |
| **Stuck `DRBD_DELETE` / `INACTIVATING` after controller restart**          | Interrupted `"prepare deletion"` or deactivation left orphaned backing volumes or permanently wedged state.                                       | Controller automatically resumes interrupted deletion once all nodes reconnect; `toggle-disk` into an already-used shared pool is rejected while in use instead of half-applying. |
| **Snapshot rollback / `make-available` failures on inactive shared pools** | Rollback failed when another node held an inactive copy; `make-available` failed with `"No active resource found"` after clean consumer shutdown. | Snapshots register on all participating nodes; inactive non-participating copies are not recreated on rollback; `make-available` activates cleanly reusing shared data.           |
| **Thin DRBD replica falsely marked `UpToDate`**                            | Newly added thin DRBD replicas could report `UpToDate` prematurely.                                                                               | Later-created thin DRBD replicas now explicitly resync from the initial replica rather than claiming `UpToDate`.                                                                  |

On Kubernetes, Piraeus Operator exposes this cleanly via `lvmPool.sharedSpace` and `lvmPool.externalLocking` (e.g., `lvmlockd`), alongside **Pod anti-affinity spreading** across nodes by default for faster failover and a watchdog that restarts the `drbd-reactor` container if its metrics endpoint stops responding.

---

## 2. Thick LVM Snapshots vs. Thin LVM / ZFS

`linstor-server 1.35.0` added snapshot support for standard (thick) `LVM` storage pools (`create`, `delete`, `restore` into a new resource, and `rollback`). Operators choosing storage pool types on Talos Linux or XCP-ng should weigh the exact trade-offs:

| Capability                                       | Thick `LVM` (`1.35.0+`)                       | `LVM_THIN`                                   | `ZFS` / `ZFS_THIN`                           |
| :----------------------------------------------- | :-------------------------------------------- | :------------------------------------------- | :------------------------------------------- |
| **Snapshot Space Reservation**                   | Reserves **100% of origin size** per snapshot | Copy-on-write (delta only)                   | Copy-on-write (delta only)                   |
| **Online Volume Resize with Snapshots**          | **Unsupported** (LVM limitation)              | Supported                                    | Supported                                    |
| **S3 / LINSTOR Backup Shipping**                 | **Unsupported**                               | Supported                                    | Supported                                    |
| **Atomic Cleanup (`truncate` / auto-RD delete)** | Supported (`1.35.0+`)                         | Supported                                    | Supported                                    |
| **Best Fit**                                     | Predictable zero-overcommit SAN/shared LUNs   | Default Kubernetes/Talos CSI & XCP-ng XOSTOR | Checksummed local NVMe pools (homelab/fleet) |

Also fixed in `1.35.0`: snapshotting an IO-suspended volume (e.g., LUKS-encrypted volumes during suspend) no longer stalls on device rescans opening suspended devices.

---

## 3. Security, TLS Rotation, H2 `2.4.240` & Upgrade Behavior Changes

Operators upgrading existing Talos/Kubernetes Piraeus clusters or XCP-ng XOSTOR pools to `linstor-server 1.35.x` must verify five breaking/hardening behavior changes:

1. **Automatic Satellite & Controller TLS Rotation**:
   - With `internalTLS` (Satellites + Controller) or `apiTLS` (Controller) enabled, Piraeus Operator now detects rotated certificates (e.g., from `cert-manager` or SPIFFE/SPIRE) and restarts the Satellite or Controller container automatically to load the new keypair, paired with `kTLS-utils 1.5.0` for kernel TLS DRBD transport.
2. **Fail-Closed Token Authentication**:
   - Token auth no longer silently disables itself when no valid token remains; all REST calls are rejected until an admin explicitly runs `linstor-config disable-token-auth`.
3. **DRBD Shared-Secret Redaction & HTTP/HTTPS Split**:
   - Failed `drbdadm adjust` ErrorReports no longer leak the DRBD shared secret in resource file dumps.
   - Setting `[http] enabled = false` now disables only plain HTTP while preserving configured HTTPS listeners.
4. **Secondary Open-Device Guard**:
   - Destructive/state-changing operations (`delete`, `deactivate`, `rollback`) are now rejected while the DRBD device is open on a `Secondary` node.
5. **H2 `1.4.197` -> `2.4.240` One-Way Migration & Automatic Daily Exports**:
   - Bundled H2 migrates automatically on upgrade, and the controller now refuses to start with a clear error if an older LINSTOR binary tries to open a database migrated by a newer version (**no silent downgrade**).
   - Built-in daily DB exports run at `04:00` by default to `/var/lib/linstor` (retaining the last 7 exports). On XCP-ng 8.3 LTS (Oct 2026 update), XOSTOR complements this by backing up the LINSTOR DB regularly and after every major operation onto both the pool master and the DRBD volume itself.

---

## 4. Concrete Recommendations for `developing-today/code` (Homelab, Talos, & `fleet`)

1. **Talos Linux + Piraeus Operator (`2.11+` / LINSTOR `1.35.3` / CSI `1.13.2`)**:
   - Enable `internalTLS` + `apiTLS` backed by `cert-manager` now that Piraeus Operator automates Satellite/Controller restarts on certificate rotation without manual DaemonSet rollouts.
   - Set `LinstorCluster.spec.maxConcurrentEvacuations: 1` (introduced in Operator `2.11.0`) for 3-node Threadripper homelab clusters so rolling Talos/ClusterAPI upgrades never evacuate two replicas simultaneously and drop DRBD quorum.
   - Keep `LVM_THIN` or `ZFS_THIN` (not thick `LVM`) for CSI volumes that require Velero/S3 snapshot shipping or online PVC expansion.
2. **XCP-ng `8.3` LTS + XOSTOR Pools**:
   - Apply the October 2026 XCP-ng 8.3 LTS update before any LINSTOR package bump so automatic LINSTOR DB backups (pool master + DRBD volume) and the missing-VG SR creation fix are active prior to the H2 `1.4.197` -> `2.4.240` schema migration.
3. **Pre-Upgrade Safety Gate**:
   - Before upgrading `linstor-server` past `1.35.0`, capture a manual DB export (since H2 `2.4.240` is a one-way migration) and verify REST API token validity (fail-closed enforcement).

---

## Related Research Catalog Entries

- [LINSTOR `1.35.2`, DRBD `9.3.4`, & Piraeus `2.11`: Consistency Groups, QoS, and RWX](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
- [LINSTOR `1.36.0`: CBT Incremental DRBD Backups, Snapshot Cloning, H2 Durability, and `drbd-utils` `9.36.2`](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
- [LINSTOR Gateway v2, `drbd-reactor` `1.11` HA NVMe-oF/iSCSI/NFS, and LINBIT Deployment Tool `1.0`](./linstor-gateway-v2-drbd-reactor-111-ha-nvmeof-iscsi-nfs-and-linbit-deployment-tool-10-2026.md)
- [DRBD 9 Mainline Linux `7.5` `for-next` (Dec 2026) & Talos LINSTOR Out-of-Tree `kmod` Elimination](./drbd-9-mainline-linux-75-for-next-dec-2026-and-talos-linstor-kmod-elimination-2026.md)
- [DRBD `9.3.5`, LINSTOR Quorum, Split-Brain, and NVMe/TCP Benchmarks](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
- [XCP-ng `8.3` LTS (Aug–Oct 2026): Live Leaf Coalesce, LINSTOR DB Backups, and XCP-ng `9.0` Alpha](./xcp-ng-83-lts-aug-oct-2026-live-leaf-coalesce-linstor-db-backups-and-xcp-ng-90-alpha-dec-2026-2026.md)
- [OpenZFS `2.3`–`2.4.5`: RAIDZ Expansion, Special VDEV, ZVOL Throttling, and LINSTOR/DRBD ZFS vs. LVM-Thin on Talos](./openzfs-23-to-245-2025-2026-raidz-expansion-special-vdev-zvol-allocation-throttling-and-linstor-drbd-zfs-vs-lvm-thin-qcow2-on-talos-2026.md)
- [`cert-manager` `v1.18`–`v1.22`: P-384 Default, ARI, ML-DSA Roadmap, and `csi-driver-spiffe`](./cert-manager-v118-to-v122-2025-2026-p384-default-ari-mldsa-roadmap-csi-driver-spiffe-and-rfc8813-key-usages-2026.md)
