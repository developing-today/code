# DRBD 9.3, LINBIT LINSTOR 1.33 & Kubernetes CSI 1.10+: Variable Bitmaps & Resync-Without-Replication

- **Slug**: `drbd-93-linstor-133-csi-resync-architecture`
- **Category**: `software-tools`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [DRBD 9.3 Variable-Granularity Bitmap & Resync Protocol](../protocols-standards/drbd93-variable-bitmap-resync-protocol.md)
  - [Declarative Cloudflare & Turso Deploy](../crosscutting/declarative-cf-turso-deploy.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)
  - [Testing Doctrine: PBT & MBT](../crosscutting/testing-doctrine-pbt-mbt.md)

## 1. Executive Summary & Release Timeline (Late 2025 – 2026)

**DRBD 9** (Distributed Replicated Block Device) and **LINSTOR** (LINBIT's cluster-wide SDS control plane) form the open-source replicated block-storage backbone for bare-metal Kubernetes (Piraeus Datastore / Cozystack), KubeVirt VM live migration, and XCP-ng (`XOSTOR`). Between November 2025 and March 2026, LINBIT shipped two milestone upgrades that directly address DRBD's longest-standing NVMe-era bottlenecks:

1. **DRBD 9.3 (November 2025)**: Introduced **variable-granularity out-of-sync bitmaps** (breaking a 25-year hardcoded 4 KiB-per-bit limit) with cross-node heterogeneous bitmap block-size interoperability, changed the default resync mode to **resync without replication**, and added **Linux 6.17** kernel compatibility (prompted in part by Proxmox VE kernel adoption).
2. **LINSTOR 1.33.1 + Operator 2.10.5 + CSI 1.10.6 (March 2026)**: Upgraded the Kubernetes LINSTOR Operator to LINSTOR `1.33.1`, DRBD `9.2.17` (staging `9.3.x` for the following feature release), and LINSTOR CSI `1.10.6` with **IPv6-only cluster fixes** and **accurate storage-pool capacity accounting when overprovisioning is disabled**.

## 2. Architecture & Design Trade-offs

### Control Plane (LINSTOR) vs. Data Plane (DRBD 9)

- **Strict Separation**: LINSTOR (`linstor-controller` + `linstor-satellite` agents) provisions LVM-thin / ZFS datasets, configures DRBD kernel resources, manages snapshots/S3 backup shipping, and exposes Kubernetes CSI + XCP-ng SMAPIv3 hooks. Crucially, **LINSTOR is never in the I/O data path**: if the LINSTOR controller crashes or restarts, existing DRBD volumes continue serving synchronous block I/O uninterrupted.
- **Replication Protocols**:
  - **Protocol C (Synchronous)**: Write completes only after local disk and remote peer disks acknowledge—zero RPO, latency bound by RTT + NVMe flush.
  - **Protocol B (Semi-Synchronous)** / **Protocol A (Asynchronous)**: Lower write latency over WAN links at the cost of RPO exposure.

### DRBD 9.3 Innovations (Verified Upstream)

- **Variable-Granularity Out-of-Sync Bitmaps**: For 25 years, DRBD mapped 1 bitmap bit strictly to 4,096 bytes (4 KiB). On multi-terabyte NVMe pools, 4 KiB bitmaps inflate metadata footprint and bitmap-scan overhead; DRBD 9.3 lets operators tune bitmap granularity per volume while still connecting peers with different bitmap block sizes.
- **Resync Without Replication (Default in 9.3.x)**: Previously, during a degraded node resync, normal application writes replicated concurrently alongside background resync streams, causing write-amplification and tail-latency spikes on the active primary. DRBD 9.3's new default defers live replication to the resyncing peer and lets the background resync sweep absorb dirty blocks—reported by LINBIT to **speed up resync completion and reduce foreground I/O latency during recovery**.

### Trade-offs

- **Out-of-Tree Kernel Module Friction**: DRBD 9.x requires compiling or loading an out-of-tree Linux kernel module (`drbd9`) matched to the exact host kernel version (unlike mainline Linux's ancient DRBD 8.4). On immutable OSes like Talos Linux, this requires Image Factory system extensions (`siderolabs/drbd`), whereas Ceph RBD/NVMe-oF uses in-tree kernel modules.
- **Write-Path Simplicity vs. Object/File Generality**: DRBD excels at ultra-low-latency POSIX block I/O (PostgreSQL, etcd, KubeVirt VMs) with minimal CPU overhead, but lacks native multi-writer POSIX filesystems (RWX requires dual-primary + cluster FS or KubeVirt live-migration-only dual-primary) and native S3 object APIs.

## 3. Failure Modes & Operational Guardrails

- **Split-Brain & Quorum Loss**: Two-node DRBD clusters without a tie-breaker witness cannot distinguish a network partition from peer failure. Always deploy **3 replicas** or **2 diskful replicas + 1 diskless tie-breaker** with `quorum=majority` and `on-no-quorum=io-error` so minority partitions fail closed instead of diverging.
- **Overprovisioning Exhaustion on LVM-Thin / ZFS**: Thin-provisioned pools that hit 100% physical allocation stall all co-located volumes. LINSTOR CSI `1.10.6`'s fix for disabled-overprovisioning capacity calculation is critical for deterministic pod scheduling in bare-metal Kubernetes.
- **Kernel Upgrade Skew**: Upgrading a Linux host kernel (e.g., to 6.17+) before a matching DRBD `9.2.16+` / `9.3.x` module is staged causes boot-time storage mount failures; pin kernel + DRBD extension hashes together in NixOS or Talos Image Factory schematics.

## 4. Cross-Platform, Kubernetes & Bare-Metal Implications

- **IPv6-Only Kubernetes Clusters**: LINSTOR CSI `1.10.6` resolved IPv6-only cluster bugs, unblocking dual-stack and IPv6-first bare-metal homelab and `Fleet` clusters.
- **Wasm / Edge**: Block-level kernel replication does not apply to Cloudflare Workers or browser Wasm; pair bare-metal LINSTOR/DRBD for regional stateful databases (`Fleet`/`Super` homelab) with Litestream/LTX or Turso/R2 for edge replicas.

## 5. Relevance to `developing-today/code` (`Fleet`, `Super`, Homelab & Nix)

- **Threadripper Homelab & `Fleet` Bare-Metal Storage**: DRBD 9.3's resync-without-replication default directly protects foreground database/VM latency when a homelab node reboots for NixOS or Talos updates.
- **Declarative Pinning**: Track the LINSTOR Operator transition from DRBD `9.2.17` to `9.3.x` and pin the exact kernel + DRBD module pair in cluster definitions so kernel bumps never break volume attachment.
- **Strict Overprovisioning Guards**: Disable thin overprovisioning on critical `Fleet` database storage classes now that LINSTOR CSI `1.10.6` accurately reports available pool capacity.

## 6. Primary Citations & Links

- [LINBIT Blog — Exciting New DRBD Features: DRBD 9.2.16 & 9.3 (Nov 2025)](https://linbit.com/blog/exciting-new-drbd-features/)
- [LINBIT Community — LINSTOR Operator 2.10.5, LINSTOR 1.33.1, DRBD 9.2.17 & CSI 1.10.6 (Mar 2026)](https://forums.linbit.com/t/linstor-operator-2-10-5/1172)
