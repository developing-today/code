# KubeVirt VM Live Migration on Talos Linux + LINSTOR/DRBD 9

- **Slug**: `kubevirt-live-migration-talos-linstor-drbd`
- **Category**: `software-tools`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [LINSTOR CSI `ReadWriteMany` Block Volumes & DRBD 9 Dual-Primary](./linstor-csi-rwx-dual-primary-kubevirt.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)
  - [Declarative Cloudflare & Turso Deploy](../crosscutting/declarative-cf-turso-deploy.md)

## 1. Executive Summary

Running **KubeVirt** on immutable **Talos Linux** nodes with **LINSTOR/DRBD 9** (the core bare-metal stack used by **Cozystack** and Piraeus Datastore) unifies Kubernetes container orchestration and hardware-isolated virtual machines on a single control plane. The hardest operational requirement for zero-downtime bare-metal maintenance—**VM live migration**—hinges on two tightly coupled layers: (1) **`ReadWriteMany` (RWX) block storage** via DRBD 9's temporary dual-primary mode guarded strictly for KubeVirt pods, and (2) **IP/MAC-preserving VM networking** via **Kube-OVN**.

In 2026, two upstream milestones solidified this stack: **LINSTOR Operator v2.10.0** (May 2026) added native RWX PVCs and volume group snapshots ([LINBIT RWX Blog](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/)), and **LINSTOR achieved Red Hat Certification for OpenShift Virtualization** (August 2026), validating end-to-end `vmLiveMigration` and `storageProfilesWithRWX` ([LINBIT OpenShift Virtualization Certification](https://linbit.com/blog/linstor-is-red-hat-certified-for-openshift-virtualization/)).

## 2. End-to-End Live Migration Architecture

### Storage Plane: LINSTOR CSI + DRBD 9 Dual-Primary Guard

During a KubeVirt live migration, both the source and target `virt-launcher` pods must attach the VM's block disk simultaneously while QEMU copies dirty RAM pages over the migration network:

1. **Block RWX (`allow-two-primaries`)**: LINSTOR places the underlying DRBD 9 resource into temporary dual-primary mode so both source and destination hypervisor nodes can attach the raw block device.
2. **Mandatory KubeVirt Label Guard**: Because raw DRBD has no internal cluster filesystem lock manager, two uncoordinated writers would corrupt data. As verified in LINBIT's August 2026 certification report ([LINBIT Certification](https://linbit.com/blog/linstor-is-red-hat-certified-for-openshift-virtualization/)), the LINSTOR CSI driver explicitly inspects the `vm.kubevirt.io/name` pod label and rejects any non-KubeVirt pod attempting to attach a block RWX volume with `FailedPrecondition`.
3. **Filesystem RWX vs. Block RWX**: For non-VM shared workloads (uploads, ML scratch), LINSTOR Operator v2.10.0 provisions an NFS export backed by DRBD and mounts it via `mount -t nfs`, reserving raw dual-primary block RWX exclusively for KubeVirt live migration ([LINBIT RWX Blog](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/)).

### Network & OS Plane: Talos Linux + Kube-OVN

As detailed in Ænix/Cozystack's Kubernetes cloud architecture ([Kubernetes Blog — DIY Cloud Part 2](https://kubernetes.io/blog/2024/04/05/diy-create-your-own-cloud-with-kubernetes-part-2/), [Cozystack Platform Stack](https://cozystack.io/docs/guides/platform-stack/)):

- **Talos Linux Kernel Extensions**: Because Talos is immutable and read-only, the DRBD kernel module (`drbd9` system extension) and `zfs`/LVM tooling must be baked into the Talos Image Factory schematic before node provisioning.
- **Kube-OVN Live Migration Continuity**: Standard flat pod CNIs drop TCP connections when a pod moves to a new node IP. **Kube-OVN** (built on Open Virtual Network) manages per-VM static IPs and MAC addresses via CRDs so a migrated KubeVirt VM retains its exact IP/MAC across bare-metal nodes without ARP/routing blackholes.

## 3. KubeVirt (Talos + LINSTOR) vs. XCP-ng + XOSTOR

| Dimension                  | KubeVirt + Talos + LINSTOR/DRBD 9 (Cozystack)             | XCP-ng 8.3 LTS + XOSTOR (DRBD 9)                           |
| -------------------------- | --------------------------------------------------------- | ---------------------------------------------------------- |
| **Control Plane**          | Unified Kubernetes API (GitOps / Flux / ArgoCD)           | XenAPI (`xapi`) + Xen Orchestra                            |
| **Host OS Model**          | Immutable API-driven Talos Linux (no SSH)                 | Traditional Linux Dom0 (SSH + `xe` CLI)                    |
| **Live Migration Storage** | LINSTOR CSI RWX block (`vm.kubevirt.io/name` guard)       | XOSTOR / LINSTOR SR over DRBD 9                            |
| **VM Networking**          | Kube-OVN (IP/MAC preservation) or Multus + macvtap        | Open vSwitch / Linux Bridge VLANs                          |
| **Tenant Hard Isolation**  | KubeVirt VMs run full guest kernels for untrusted tenants | Xen Type-1 hypervisor isolation                            |
| **Best Fit in `Fleet`**    | Unified K8s + VM homelab/bare-metal PaaS                  | Dedicated virtualization cluster with minimal K8s overhead |

## 4. Failure Modes & Operational Hazards

1. **DRBD Split-Brain During Migration Abort**: If the storage replication network partitions mid-migration while both nodes are temporarily primary, DRBD quorum policies (`quorum majority` + `on-no-quorum io-error`) must fence the minority side immediately; a 2-node cluster without a diskless tie-breaker witness is unsafe for dual-primary migration.
2. **Missing Talos Extension on Upgrade**: Upgrading Talos Linux without matching the schematic's DRBD kernel extension version breaks LINSTOR satellite startup on reboot. Always pin Image Factory schematic IDs in GitOps/Omni configs.
3. **Storage vs. Migration Bandwidth Contention**: Running QEMU RAM migration and DRBD synchronous block replication (`Protocol C`) over a single saturated 1 GbE link stalls VM I/O and prevents live-migration convergence. Separate node, storage replication, and migration traffic onto dedicated VLANs/NICs (10 GbE+ recommended).

## 5. Cross-Platform, Edge & Fleet Implications

- **Hard Multi-Tenancy for Untrusted Workloads**: Per the Kubernetes blog analysis, VMs inside KubeVirt allow running untrusted tenant workloads (such as customer-supplied build runners, Nix builders, or game-server hosts) with kernel-level isolation alongside regular Kubernetes pods.
- **Consistent Multi-Disk Snapshots**: LINSTOR Operator v2.10.0's **Volume Group Snapshots** allow taking crash-consistent point-in-time snapshots across multi-volume VMs (root + data disk) before upgrades or migrations.

## 6. Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Threadripper Cluster**: When rolling Talos Linux kernel/OS upgrades on bare-metal Fleet nodes, KubeVirt + LINSTOR RWX block volumes + Kube-OVN enable draining nodes with zero VM downtime—provided a 3-node (or 2+1 diskless witness) DRBD quorum topology is enforced.
- **Cozystack Naming Confirmation**: Confirmed canonical project name is **Cozystack** (`cozystack.io`, by Ænix; not "Comfy stack"), combining Talos Linux, LINSTOR/DRBD, KubeVirt, and Kube-OVN.
- **Strict Network Segmentation**: Reserve a dedicated 10 GbE+ VLAN for DRBD replication + KubeVirt migration traffic so live migrations never starve etcd Raft heartbeats.

## 7. Primary Citations

- LINBIT Blog (May 19, 2026), [Creating ReadWriteMany Persistent Volumes in Kubernetes by Using LINSTOR (Operator v2.10.0)](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/)
- LINBIT Blog (Aug 11, 2026), [LINSTOR is Red Hat Certified for OpenShift Virtualization (`vmLiveMigration` & `vm.kubevirt.io/name` Guard)](https://linbit.com/blog/linstor-is-red-hat-certified-for-openshift-virtualization/)
- Kubernetes Blog (Andrei Kvapil / Ænix), [DIY: Create Your Own Cloud with Kubernetes (Part 2 — Talos, Piraeus/LINSTOR, KubeVirt & Kube-OVN)](https://kubernetes.io/blog/2024/04/05/diy-create-your-own-cloud-with-kubernetes-part-2/)
- Cozystack Documentation (Dec 2026), [Cozystack Platform Stack](https://cozystack.io/docs/guides/platform-stack/)
