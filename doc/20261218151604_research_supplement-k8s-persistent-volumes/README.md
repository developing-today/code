# Research Supplement: Kubernetes Persistent Volumes (PV / PVC)

- **Batch**: `21513-b352` (`code-producer-seat`)
- **Track / Cells**: Track F (`F466`-`F468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Persistent Volumes_ -- https://kubernetes.io/docs/concepts/storage/persistent-volumes/

## 1. PV/PVC Decoupling, Provisioning, and 1:1 Binding Lifecycle (F466)

Kubernetes separates cluster storage infrastructure (**`PersistentVolume` / PV**, cluster-scoped) from workload storage requests (**`PersistentVolumeClaim` / PVC**, namespace-scoped):

1. **Static vs. Dynamic Provisioning**:
   - **Static**: Cluster administrators pre-create `PV` objects backed by storage (CSI drivers, NFS, local disks).
   - **Dynamic**: When a `PVC` references a `StorageClass` (or inherits the cluster default `StorageClass`), the CSI provisioner dynamically creates the backing volume and its `PV` object on demand.
2. **Exclusive 1:1 Binding**:
   - The control-plane PV controller matches an unbound `PVC` to a compatible `Available` `PV` (matching `storageClassName`, `accessModes`, `volumeMode`, label `selector`, and `capacity >= requested`).
   - Once bound (`status.phase: Bound`), the pairing is strictly 1:1 (`pv.spec.claimRef` points to the PVC's UID/name/namespace).
3. **Volume Modes**:
   - `Filesystem` (default): Formatted and mounted as a directory inside the container.
   - `Block`: Exposed directly as a raw block device (`volumeDevices`) with no filesystem layer.

## 2. Access Modes, Reclaim Policies, and Storage Protection (F467)

- **Access Modes (`spec.accessModes`)**:
  - `ReadWriteOnce` (`RWO`): Read-write mounted by a single **node** (multiple Pods on that same node may access it).
  - `ReadOnlyMany` (`ROX`): Read-only mounted across many nodes.
  - `ReadWriteMany` (`RWX`): Read-write mounted concurrently across many nodes.
  - `ReadWriteOncePod` (`RWOP`): Read-write restricted to a **single Pod** across the entire cluster (enforced for CSI volumes).
- **Reclaim Policies (`persistentVolumeReclaimPolicy`)**:
  - **`Retain`**: Deleting the `PVC` moves the `PV` to `Released` phase; data and external volume remain intact until manual admin cleanup/reclamation (`claimRef` still blocks automatic re-binding).
  - **`Delete`** (default for dynamically provisioned PVs): Deleting the `PVC` automatically deletes both the `PV` object and the external backing storage asset.
  - **`Recycle`** (deprecated): Performs basic scrub (`rm -rf /thevolume/*`); replaced by dynamic provisioning.
- **In-Use Protection Finalizers**:
  - `kubernetes.io/pvc-protection` prevents deletion of a `PVC` while actively mounted by any non-terminated Pod (stays in `Terminating` until Pods stop).
  - `kubernetes.io/pv-protection` prevents deletion of a `PV` while bound to a `PVC`.

## 3. Volume Expansion and Spec-Gen Invariants (F468)

- **Online Expansion**: If the `StorageClass` sets `allowVolumeExpansion: true`, increasing `pvc.spec.resources.requests.storage` triggers CSI controller/node resize; shrinking a PVC capacity is forbidden by admission validation.
- **PVC & Storage Controller Test Targets**:
  1. Verify a `PVC` requesting `10Gi` does not bind to a `PV` with `5Gi` capacity or mismatched `storageClassName` / `volumeMode`.
  2. Verify deleting a `PVC` bound to a `Retain` `PV` transitions the `PV` to `Released` (not `Available`) and preserves `spec.claimRef` so no other `PVC` can silently steal prior tenant data.
  3. Verify deleting a `PVC` currently mounted by a running Pod leaves the `PVC` in `Terminating` due to `kubernetes.io/pvc-protection` until the Pod terminates.
  4. Verify patching `pvc.spec.resources.requests.storage` to a smaller value is rejected by API validation.
- **Primary Source**: Kubernetes Documentation, *Persistent Volumes* -- https://kubernetes.io/docs/concepts/storage/persistent-volumes/
