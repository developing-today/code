# LINBIT DRBD 9, LINSTOR Gateway & `drbd-reactor` NVMe-oF High Availability

- **Status:** `Deep Research Complete (r2)`
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`linstor-backup-shipping-s3-r2-snapshots.md`](linstor-backup-shipping-s3-r2-snapshots.md), [`turso-libsql.md`](turso-libsql.md), [`security-fail-closed-jurisdictions.md`](../crosscutting/security-fail-closed-jurisdictions.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

The LINBIT software-defined storage (SDS) stack combines three distinct, composable layers for shared-nothing bare-metal high availability: **DRBD 9** (Linux kernel block-level replication), **LINSTOR** (control plane managing LVM/thin-LVM/ZFS backing pools and DRBD resources across nodes), and **`drbd-reactor`** (a lightweight, event-driven Rust daemon whose `promoter` plugin turns DRBD quorum events into deterministic service failover without requiring Corosync/Pacemaker). **LINSTOR Gateway** layers on top to provision highly available **NVMe-oF/TCP**, **iSCSI**, and **NFS** exports by orchestrating both LINSTOR resources and `drbd-reactor` promoter configurations.

## 2. Architecture, Mechanics & Specification

### 2.1 Control Plane vs. Data Plane Separation

- **LINSTOR Controller (`linstor-controller`)**: Stateful control plane storing cluster topology, storage pool definitions, and resource metadata. Crucially, **data-plane I/O never passes through the controller** — if the controller goes offline, existing DRBD volumes continue serving reads and writes uninterrupted; only provisioning/mutation APIs pause until the controller recovers ([LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/), [LINSTOR Gateway Guide](https://linbit.com/drbd-user-guide/linstorgateway-guide-1_0-en/)).
- **LINSTOR Satellite (`linstor-satellite`)**: Stateless per-node agent managing local LVM, thin-LVM, ZFS ZVOL, or loop-backed storage pools and configuring local DRBD 9 kernel resources.
- **Controller HA via `drbd-reactor`**: Rather than relying on an external cluster manager, the LINSTOR controller's own database can sit on a 3-way DRBD volume promoted by `drbd-reactor`, with `linstor-gateway` servers deployed on every candidate controller node and configured with the full controller node list ([LINSTOR Gateway Guide](https://linbit.com/drbd-user-guide/linstorgateway-guide-1_0-en/)).

### 2.2 `drbd-reactor` Promoter & OCF Compatibility

- **`drbd-reactor` `promoter` plugin**: Listens directly to `drbdsetup events2` kernel netlink streams. When a DRBD resource transitions to `may_promote:yes` (requiring DRBD 9 quorum), `drbd-reactor` starts an ordered list of systemd units or Pacemaker-compatible **OCF Resource Agents** (such as virtual IP, NVMe-oF target, iSCSI target, or NFS export) on the winning node ([LINSTOR Gateway Guide](https://linbit.com/drbd-user-guide/linstorgateway-guide-1_0-en/)).
- **Why this replaces Pacemaker for storage gateways**: Pacemaker + Corosync introduces a separate membership layer that can disagree with DRBD's own quorum state, requiring STONITH fencing integration to prevent split-brain. `drbd-reactor` binds failover strictly to DRBD's kernel-enforced quorum and `on-no-quorum io-error` policy, cutting operational surface area dramatically.

### 2.3 LINSTOR Gateway NVMe-oF/TCP Exports

- Running `linstor-gateway nvme create` provisions a replicated LINSTOR DRBD resource and emits the matching `drbd-reactor` promoter TOML config to export that block device over **NVMe-oF/TCP** with a floating service IP ([LINSTOR User Guide](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)).
- External compute nodes (including immutable OS nodes, hypervisors, or bare-metal workers without local NVMe capacity) connect via standard Linux `nvme-tcp` multipathing and reconnect cleanly upon promoter failover.

## 3. History, Evolution & Trade-Offs

| Dimension                | `drbd-reactor` + LINSTOR Gateway                  | Pacemaker + Corosync + DRBD | Ceph RBD (RADOS)            |
| :----------------------- | :------------------------------------------------ | :-------------------------- | :-------------------------- |
| **Failover authority**   | DRBD 9 kernel quorum (`events2`)                  | Corosync ring + STONITH     | Monitor Paxos + OSD peering |
| **Write path**           | Kernel block replication (1 network hop)          | Kernel block replication    | Userspace RADOS + BlueStore |
| **Backing storage**      | Standard LVM / thin-LVM / ZFS ZVOL                | Standard LVM / ZFS          | Proprietary BlueStore       |
| **Recovery without SDS** | Raw block device readable by standard Linux tools | Raw block device readable   | Requires Ceph cluster/tools |
| **Scale sweet spot**     | 3–30 bare-metal nodes, ultra-low latency          | 2–16 nodes                  | 6–1000+ nodes, multi-PB     |

- **Verified recovery advantage**: Because DRBD replicates raw block devices on top of standard LVM/ZFS volumes, data remains directly inspectable and recoverable with standard Linux tools even if DRBD and LINSTOR are completely stopped ([LINBIT Shared-Nothing HA](https://linbit.com/blog/shared-nothing-high-availability/)).
- **Trade-off (thin-LVM vs. ZFS)**: Thin-LVM paired with LINBIT's `thin-send-recv` yields lower RAM overhead and predictable NVMe IOPS, whereas ZFS ZVOLs add end-to-end block checksums and native `zfs send`/`recv` at the cost of ARC memory tuning and higher write amplification on small random writes.

## 4. Failure Modes & Operational Gotchas

1. **2-node tie-breaker omission**: Running DRBD 9 with 2 diskful replicas and no diskless tie-breaker node breaks automatic quorum failover; always deploy 3 nodes (at least 2 diskful + 1 diskless tie-breaker).
2. **Encrypted controller restart lock**: When LINSTOR's built-in encryption passphrase is enabled (for example, for S3 backup shipping credentials or LUKS volumes), restarting `linstor-controller` locks the encryption layer until the passphrase is re-entered or automated via a secure secrets injection path ([LINBIT Storj DR Guide](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/)).
3. **Replication is not backup**: DRBD synchronously mirrors accidental `DROP TABLE`, filesystem corruption, or ransomware writes across all replicas within milliseconds. Off-cluster snapshot shipping is mandatory for disaster recovery ([LINBIT Snapshot Shipping](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)).
4. **Promoter unit ordering / hang on demotion**: If a client holds an open file descriptor or stale NVMe-oF/NFS mount on the active node during demotion, `drbd-reactor` must cleanly tear down the export unit (`on-drbd-demote-failure = "reboot"` or strict systemd `StopTimeoutSec`) so the secondary can promote without stalling.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux-kernel-specific data plane**: DRBD 9 and Linux `nvme-tcp` target/initiator are Linux-only; there is no Wasm or Android host equivalent.
- **Edge & client integration**: Wasm/Cloudflare Workers and Android clients never speak NVMe-oF directly — they consume stateful services (PostgreSQL, SpiceDB, SeaweedFS/S3, or regional SQLite/libSQL primaries) whose durable storage sits on LINSTOR/DRBD volumes in `Fleet` bare-metal nodes.

## 6. Evidence Quality & Source Separation

- **Verified facts**: Control/data-plane separation, `drbd-reactor` promoter OCF compatibility, LINSTOR Gateway NVMe-oF/iSCSI/NFS orchestration, standard Linux tool recoverability, and controller restart passphrase behavior are directly verified in official LINBIT User Guides and engineering docs.
- **Operational guidance**: 3-node tie-breaker sizing and ZFS vs. thin-LVM IOPS/RAM trade-offs reflect established bare-metal SRE practice; exact IOPS/p99 numbers require benchmarking on target NVMe hardware.

## 7. Related Entities for Recursive Discovery

- [`linstor-backup-shipping-s3-r2-snapshots.md`](linstor-backup-shipping-s3-r2-snapshots.md) — Off-site incremental snapshot shipping (`thin-send-recv` / `zfs send`) to S3/Cloudflare R2.
- **Linux `nvmet-tcp` & NVMe-oF ANA (Asymmetric Namespace Access)** — Multipath failover semantics for active/passive targets.
- **Piraeus Datastore Operator v2** — Open-source Kubernetes/Talos packaging of LINSTOR + DRBD 9.

## Supplemental: Relevance to `developing-today/code`

- **`Fleet` bare-metal & homelab cluster**: Using LINSTOR + `drbd-reactor` (and LINSTOR Gateway NVMe-oF where external hypervisors or non-CSI nodes need HA block devices) provides sub-millisecond replicated storage for PostgreSQL, SpiceDB, and VM disks without the memory/CPU tax of a small Ceph cluster.
- **Disaster recovery pairing**: Combine local DRBD 9 quorum replication with [`linstor-backup-shipping-s3-r2-snapshots.md`](linstor-backup-shipping-s3-r2-snapshots.md) to ship encrypted incremental deltas to Cloudflare R2 so cluster-wide failure or logical corruption remains recoverable.

## 8. Primary Citations & Links

- [LINSTOR User Guide — LINBIT](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)
- [LINSTOR Gateway User Guide — LINBIT](https://linbit.com/drbd-user-guide/linstorgateway-guide-1_0-en/)
- [Shared-Nothing High-Availability Architecture with DRBD — LINBIT](https://linbit.com/blog/shared-nothing-high-availability/)
- [Controlling Data Replication with Snapshot Shipping Using LINSTOR — LINBIT](https://linbit.com/blog/replicating-data-in-distributed-systems-by-using-snapshot-shipping-in-linstor/)
- [Using LINSTOR with Storj S3 Storage for Disaster Recovery — LINBIT](https://linbit.com/blog/using-linstor-with-storj-s3-storage-for-disaster-recovery/)
