# Kubernetes KEP-1710: Constant-Time SELinux Volume Relabeling via Mount Options (`SELinuxMount`)

- **Track / Cells**: Track F (`F352`-`F354`)
- **Batch**: `21513-b267`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

On Linux nodes running SELinux in enforcing mode, traditional Kubernetes volume mounting passes `:Z` to the container runtime so the runtime recursively traverses and relabels every file on a mounted volume before container startup. For persistent volumes containing millions of files or backed by remote filesystems, recursive relabeling introduces severe Pod startup latency.

**KEP-1710** (_Speed up SELinux volume relabeling using mounts_) eliminates recursive traversal by mounting eligible volumes with the `-o context=<SELinux label>` mount option, applying the SELinux label across the entire mount in **O(1) constant time**.

## Preconditions for Constant-Time `-o context=` Mounting

For kubelet to apply the SELinux label at mount time instead of delegating recursive relabeling to the container runtime, all of the following conditions must hold:

1. **Host SELinux Support**: The node OS supports SELinux (`/etc/selinux/config` exists and `/sys/fs/selinux` is mounted as `selinuxfs`; otherwise `util-linux` `/bin/mount` silently discards SELinux mount options).
2. **Explicit `seLinuxOptions.level`**: The Pod's `spec.securityContext.seLinuxOptions.level` (or every container's `securityContext.seLinuxOptions.level`) is explicitly specified. Kubelet fills missing `user`, `role`, and `type` fields from OS defaults (typically `system_u`, `system_r`, `container_t`). If `level` is omitted, the container runtime allocates a random MCS level after mount and must still relabel recursively.
3. **Driver Capability**: The volume plugin (such as in-tree `fc` or `iscsi`) or CSI driver explicitly advertises support by setting `seLinuxMount: true` on its `CSIDriver` object.
4. **Access Mode and Feature Gates**:
   - `SELinuxMountReadWriteOncePod` (GA by Kubernetes v1.36) enables mount-option labeling for PVCs using `accessModes: ["ReadWriteOncePod"]`.
   - Extending `-o context=` to all other access modes is governed by `SELinuxChangePolicy` (GA in v1.36) and `SELinuxMount` (Beta, disabled by default in v1.36), with `spec.securityContext.seLinuxChangePolicy` set to `MountOption` (or omitted when `SELinuxMount` is enabled).

## First-Mount Semantics and Multi-Pod Conflict Trade-Offs

Linux filesystems enforce `-o context=` on the **first mount** of a volume; bind mounts inherit the original context, and attempting a second mount of the same volume with a different `-o context=` fails unless the shared filesystem supports an isolation mount option (such as NFS `nosharecache` or CIFS `nosharesock`; CephFS and GlusterFS require no extra flag).

- **Conflict Behavior**: If Pod A already has a volume mounted with one SELinux label and Pod B tries to mount the same volume on the same node with a different SELinux label (or without one), Pod B remains in `ContainerCreating` until Pod A releases the volume. Under the older recursive behavior, Pod B would silently relabel all files out from under Pod A, causing `EPERM` failures in Pod A.
- **Explicit Opt-Out (`seLinuxChangePolicy: Recursive`)**: Workloads that intentionally mix Pods with different SELinux labels on different `subPath`s of the same volume (or mix privileged and unprivileged Pods) can opt out by setting `spec.securityContext.seLinuxChangePolicy: Recursive`.
- **Cluster Upgrade Auditing**: Before enabling `SELinuxMount` cluster-wide, operators can enable `selinux-warning-controller` in `kube-controller-manager` and monitor the `selinux_warning_controller_selinux_volume_conflict` metric to locate Pods that require either `seLinuxChangePolicy: Recursive` or security-context alignment.

## Primary Sources

- [Kubernetes KEP-1710: Speed up SELinux volume relabeling using mounts](https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/1710-selinux-relabeling/README.md)
- [Kubernetes Blog (2026): SELinux Volume Label Changes goes GA](https://kubernetes.io/blog/2026/04/22/breaking-changes-in-selinux-volume-labeling/)
- [Kubernetes Blog (2023): Kubernetes 1.27 Efficient SELinux volume relabeling (Beta)](https://kubernetes.io/blog/2023/04/18/kubernetes-1-27-efficient-selinux-relabeling-beta/)
  **KEP-1710** (_Speed up SELinux volume relabeling using mounts_) eliminates recursive traversal by mounting eligible volumes with the `-o context=<SELinux label>` mount option, applying the SELinux label across the entire mount in **O(1) constant time**.
