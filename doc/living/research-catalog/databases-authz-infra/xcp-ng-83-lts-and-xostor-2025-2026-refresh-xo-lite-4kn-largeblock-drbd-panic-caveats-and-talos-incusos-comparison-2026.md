# XCP-ng `8.3` LTS & XOSTOR (`2025`–`2026`) Refresh: LTS Operations, `largeblock` 4Kn, DRBD Panic Caveats & Homelab Fit vs. Talos / IncusOS

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r2` (Deep Research Refresh — complements `incusos-with-linstor-vs-talos-linux-and-xcp-ng`)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [IncusOS + LINSTOR vs. Talos Linux & XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [KubeVirt `v1.5`–`v1.10` + Talos & LINSTOR Live Migration](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
  - [Cozystack `v0.31`–`v1.6.0` (Talos + KubeVirt + LINSTOR Bare-Metal Cloud)](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)
  - [Starter: XCP-ng `8.3` LTS vs. Talos/KubeVirt & IncusOS+LINSTOR for Threadripper Homelab](./starter-xcp-ng-83-lts-vs-talos-kubevirt-and-incusos-linstor-for-threadripper-homelab-2026.md)

## 1. What Changed in `2025`–`2026`

On **June 16, 2025**, **XCP-ng `8.3`** formally transitioned to a **Long-Term Support (LTS)** release model with conservative maintenance updates ([XCP-ng 8.3 LTS Docs, updated Oct 11, 2026](https://docs.xcp-ng.org/releases/release-8-3/)). While `8.3` LTS delivers strong enterprise Xen virtualization features—Xen Orchestra Lite (XO Lite), Windows 11 + vTPM, Guest UEFI Secure Boot, API-driven PCI passthrough, VM anti-affinity, migration stream compression, and VM snapshots with disk exclusion—its hyperconverged storage layer (**XOSTOR**, built on LINSTOR/DRBD) experienced notable stability friction in 2026.

## 2. XCP-ng `8.3` LTS Verified Capabilities & Operational Details

From [XCP-ng 8.3 LTS Documentation](https://docs.xcp-ng.org/releases/release-8-3/):

- **Storage & Hardware**:
  - **4K Native (`4Kn`) Disks**: Added the `largeblock` local SR driver, which works around legacy storage-stack limitations by transparently emulating 512B blocks (at a documented performance cost).
  - **Upgrade-Safe Multipath**: `/etc/multipath/conf.d/custom.conf` is now preserved across upgrades (while direct edits to `/etc/multipath.conf` are overwritten).
  - **Updated Packages**: Alternate kernel `4.19.316`, ZFS `2.1.15` (existing pools may need `zpool upgrade`), `netdata 1.44.3`, updated alternate NIC drivers (`intel-i40e-alt`, `intel-ice-alt`, `tg3-module-alt`, `mlx4-modules-alt`), and Python 3 port of nearly all host components.
- **Security & Networking**:
  - IPv6 support added, with two notable caveats: `https-only` (disabling port 80) only blocks IPv4 while leaving port 80 open over IPv6, and emergency network resets previously fell back to IPv4+DHCP (fixed in Jan/Sep 2025 XAPI/`xsconsole` updates).
  - Strict TLS certificate verification and host-certificate key-size upgrade checks.
- **Deprecations & Upgrade Gotchas**:
  - **PV VMs** cannot be live-migrated to `8.3` hosts; old experimental `ext4` SR driver removed; GlusterFS untested; **nested virtualization** regressed unintentionally.
  - A UEFI VM started once on `8.3` cannot boot if moved back to `8.2.1`.

## 3. XOSTOR (LINSTOR/DRBD on XCP-ng) 2026 Reality Check

- **Verified Field Failure Modes**: Community reports on the [XCP-ng XOSTOR Forum](https://xcp-ng.org/forum/category/20/xostor) and [Topic #12309 (Jun–Jul 2026)](https://xcp-ng.org/forum/topic/12309/xcp-ng-server-crashed-rebooted-due-to-issues-with-drbd-linstor) document host kernel panics (`General Protection Fault` at `drbd_bm_count_bits+0x223/0x300 [drbd]`) when a peer storage source drops to zero capacity mid-flight while DRBD evaluates shrinking bitmaps, alongside May 2026 XCP-ng update regressions impacting XOSTOR.
- **Architectural Implication**: XCP-ng's Dom0 relies on a conservative, older Linux kernel (`4.19.x` alt-kernel / CentOS-derived Dom0 lineage), creating an inherent friction layer when stacking fast-moving DRBD 9 / LINSTOR storage updates on top—whereas Talos Linux (`6.x` immutable kernel) and IncusOS track modern upstream kernels and LINSTOR/DRBD releases much more cleanly.

## 4. Concrete Relevance to `developing-today/code` (Threadripper Homelab & `fleet`)

- **When XCP-ng `8.3` LTS Still Wins**: Traditional VM-first fleets needing Windows 11 + vTPM, Xen Orchestra's polished backup/replication UI, and conservative multi-year LTS patching over dedicated NFS/iSCSI/ZFS storage (not XOSTOR).
- **Why Talos + KubeVirt + LINSTOR (or IncusOS + LINSTOR) Wins for Drew's Threadripper Cluster**: If the goal is Kubernetes-native `fleet` / `super` / `id` workloads alongside occasional VMs on hyperconverged NVMe LINSTOR/DRBD storage, [Talos + KubeVirt](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md) (or [Cozystack](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md) / [IncusOS](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)) avoids XCP-ng Dom0 kernel lag, XOSTOR update fragility, and the nested-virtualization regression.
