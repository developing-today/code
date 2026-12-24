# LINSTOR CSI `ReadWriteMany` Block Volumes & DRBD 9 Dual-Primary for KubeVirt

- **Slug**: `linstor-csi-rwx-dual-primary-kubevirt`
- **Category**: `software-tools`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [KubeVirt VM Live Migration on Talos Linux + LINSTOR/DRBD 9](./kubevirt-live-migration-talos-linstor-drbd.md)

## Overview

Starting with **LINSTOR Operator v2.10.0** (May 2026), LINSTOR CSI supports two distinct `ReadWriteMany` (RWX) paths in Kubernetes: **NFS-backed filesystem RWX** for general multi-pod workloads and **DRBD 9 dual-primary block RWX** strictly gated by the `vm.kubevirt.io/name` pod label for KubeVirt live migration ([LINBIT RWX Blog](https://linbit.com/blog/creating-readwritemany-persistent-volumes-in-kubernetes-by-using-linstor/), [LINBIT Certification](https://linbit.com/blog/linstor-is-red-hat-certified-for-openshift-virtualization/)).

## Initial Takeaways & Open Questions

- **Safety Boundary**: Rejecting non-KubeVirt pods with `FailedPrecondition` eliminates accidental dual-primary filesystem corruption while allowing QEMU to coordinate handoff cleanly.
- **Next Deep-Research Questions**:
  1. Document exact `StorageClass` parameters (`allowRemoteVolumeAccess`, `property.linstor.csi.linbit.com/DrbdOptions/Net/allow-two-primaries`) for Piraeus Operator v2 on Talos Linux.
  2. Benchmark live-migration convergence time and IOPS impact under DRBD Protocol C on 10 GbE vs. 25 GbE links.
