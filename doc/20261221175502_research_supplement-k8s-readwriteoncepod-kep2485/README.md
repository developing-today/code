# Research Supplement: Kubernetes KEP-2485 -- `ReadWriteOncePod` PersistentVolume Access Mode

- **Batch**: `21513-b501` (`offset-producer-seat`, Track F `F664-F666`)
- **Primary Sources**:
  - Kubernetes SIG Storage & SIG Scheduling, _KEP-2485: ReadWriteOncePod PersistentVolume AccessMode_ ([GitHub KEP README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/2485-read-write-once-pod-pv-access-mode/README.md), [Enhancement Issue #2485](https://github.com/kubernetes/enhancements/issues/2485)).
  - Kubernetes Blog, _Introducing Single Pod Access Mode for PersistentVolumes_ ([kubernetes.io](https://kubernetes.io/blog/2021/09/13/read-write-once-pod-access-mode-alpha/)).

## 1. Problem Statement: Node-Scoped `ReadWriteOnce` vs. Pod-Scoped Safety

Prior to Kubernetes v1.22, PersistentVolumes (PVs) and PersistentVolumeClaims (PVCs) supported three access modes: `ReadWriteOnce` (RWO), `ReadOnlyMany` (ROX), and `ReadWriteMany` (RWX).

Crucially, **`ReadWriteOnce` restricts read-write mounting to a single node, NOT a single pod**. Multiple pods co-located on the same node can simultaneously mount and write to the same RWO volume, which risks silent data corruption for stateful workloads that assume strictly single-writer semantics (e.g., embedded databases, WAL-backed single-instance services). Workarounds such as forcing one pod per node wasted cluster capacity.

## 2. Design and Enforcement Architecture

KEP-2485 introduces a fourth access mode, **`ReadWriteOncePod` (RWOP)**, for CSI volumes, restricting read-write access to at most one pod across the entire cluster. Enforcement spans three layers:

1. **CSI Specification v1.5.0 Capability Mapping**:
   - `ReadWriteOncePod` maps to CSI's `SINGLE_NODE_SINGLE_WRITER` capability.
   - `ReadWriteOnce` maps to `SINGLE_NODE_MULTI_WRITER` when supported by the CSI driver (preserving multi-pod-on-one-node compatibility).
2. **Scheduler Enforcement and Preemption (`kube-scheduler`)**:
   - The `VolumeBinding` / RWOP scheduling filter checks whether any active pod already uses a `ReadWriteOncePod` PVC.
   - A lower- or equal-priority pod requesting an in-use RWOP PVC is marked `UnschedulableAndUnresolvable`.
   - Added in Beta (`kubernetes#114051`): a **higher-priority** pod requesting an in-use RWOP PVC triggers scheduler **preemption** of the lower-priority pod currently holding the volume.
3. **Node Mount Enforcement (`kubelet`)**:
   - Even if two pods referencing the same RWOP PVC land on the same node (e.g., during version skew or manual binding), `kubelet` rejects mounting the volume for the second pod.

## 3. Graduation Timeline

- **Alpha (Kubernetes v1.22)**: Introduced behind the `ReadWriteOncePod` feature gate on `kube-apiserver`, `kube-scheduler`, and `kubelet`, requiring CSI spec v1.5.0+ and updated CSI sidecars.
- **Beta (Kubernetes v1.27)**: Added scheduler preemption support and graduated to Beta (`kubernetes#114494`).
- **Stable / GA (Kubernetes v1.29)**: Graduated to GA (`kubernetes#121077`), always enabled for CSI volumes.

## 4. Upgrade and Version Skew Caveats

- **Upgrade order**: Upgrade CSI sidecars (`external-provisioner`, `external-attacher`, `external-resizer`, etc.) before enabling or adopting `ReadWriteOncePod` workloads.
- **Skew risk**: If `kube-apiserver` accepts `ReadWriteOncePod` while an older `kube-scheduler` or `kubelet` does not understand it, two pods could be scheduled to the same node and `kubelet` would map the mode to `UNKNOWN` without enforcing single-pod mount exclusivity.

## 5. References

1. _KEP-2485: ReadWriteOncePod PersistentVolume AccessMode_: https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/2485-read-write-once-pod-pv-access-mode/README.md
2. _Kubernetes Enhancement Tracking Issue #2485_: https://github.com/kubernetes/enhancements/issues/2485
3. _Kubernetes Blog -- Introducing Single Pod Access Mode for PersistentVolumes_: https://kubernetes.io/blog/2021/09/13/read-write-once-pod-access-mode-alpha/
