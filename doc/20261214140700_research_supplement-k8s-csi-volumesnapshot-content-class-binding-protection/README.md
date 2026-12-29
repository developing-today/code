# Research Supplement: Kubernetes CSI `VolumeSnapshot`, `VolumeSnapshotContent` & `VolumeSnapshotClass`

- **Batch**: `21513-b161` (`code-producer-seat`)
- **Track / Cells**: Track F (`F211`-`F213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Volume Snapshots - Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/volume-snapshots/) and [Volume Snapshot Classes - Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/volume-snapshot-classes/), covering the three-resource CSI snapshot API (`snapshot.storage.k8s.io/v1`), binding lifecycle, per-driver default class rules, and PVC deletion protection.

## 2. Resource Model & Provisioning Modes (`F211`)

Kubernetes models storage snapshots in direct analogy to `PersistentVolume` / `PersistentVolumeClaim` / `StorageClass`:

- **`VolumeSnapshotContent`** (cluster-scoped): Represents an actual storage-system snapshot provisioned by an administrator or dynamically by the CSI snapshot controller.
- **`VolumeSnapshot`** (namespaced): A user's request for a snapshot of a volume.
- **`VolumeSnapshotClass`** (cluster-scoped, immutable after creation): Declares the CSI `driver`, `deletionPolicy`, and driver-specific `parameters`. Requires the VolumeSnapshot CRDs to be installed first.
- **Pre-provisioned vs. Dynamic**:
  - _Pre-provisioned_: An admin creates `VolumeSnapshotContent` objects pointing to existing storage snapshots; a user's `VolumeSnapshot` binds 1:1 to a matching content object (remaining unbound until it exists).
  - _Dynamic_: A user creates a `VolumeSnapshot` referencing a source `PersistentVolumeClaim` (PVC), and the snapshot controller dynamically takes the snapshot via the CSI driver and binds a 1:1 `VolumeSnapshotContent`.

## 3. `VolumeSnapshotClass` Defaulting & `deletionPolicy` (`F212`)

- **Per-CSI-driver default classes**: Setting `snapshot.storage.kubernetes.io/is-default-class: "true"` designates a default `VolumeSnapshotClass`. Multiple defaults may coexist in a cluster _provided each targets a unique CSI driver_. When a `VolumeSnapshot` omits `volumeSnapshotClassName`, Kubernetes matches the default class whose CSI `driver` matches the source PVC's `StorageClass` driver. Defining two default classes for the _same_ CSI driver causes snapshot creation to fail.
- **`deletionPolicy` (`Retain` vs. `Delete`)**: Required field controlling what happens when a bound `VolumeSnapshot` is deleted:
  - `Delete`: Deletes both the `VolumeSnapshotContent` object and the underlying storage-system snapshot.
  - `Retain`: Keeps both the `VolumeSnapshotContent` object and the underlying storage snapshot intact after `VolumeSnapshot` deletion.

## 4. PVC as Snapshot Source Protection (`F213`)

- **In-use PVC deletion postponement**: While a snapshot is actively being taken from a `PersistentVolumeClaim`, Kubernetes marks that PVC as in-use. If a user deletes the PVC while snapshotting is in progress, the API server postpones actual removal of the PVC until the snapshot reaches `readyToUse` or is aborted, preventing mid-snapshot data loss.

## 5. Actionable Engineering & Cluster Ops Takeaways

1. **Enforce at most one default `VolumeSnapshotClass` per CSI driver**: Duplicate default annotations for the same driver break dynamic snapshots that omit `volumeSnapshotClassName`.
2. **Use `deletionPolicy: Retain` for backup/compliance classes**: Prevent accidental namespace deletion from wiping out underlying storage snapshots.
3. **Treat `VolumeSnapshotClass` objects as immutable**: To change driver parameters or deletion policy, create a new versioned class name rather than attempting in-place edits.

## 6. References

- [Volume Snapshots - Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/volume-snapshots/)
- [Volume Snapshot Classes - Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/volume-snapshot-classes/)
  - _Pre-provisioned_: An admin creates `VolumeSnapshotContent` objects pointing to existing storage snapshots; a user's `VolumeSnapshot` binds 1:1 to a matching content object (remaining unbound until it exists).
  - _Dynamic_: A user creates a `VolumeSnapshot` referencing a source `PersistentVolumeClaim` (PVC), and the snapshot controller dynamically takes the snapshot via the CSI driver and binds a 1:1 `VolumeSnapshotContent`.
- **Per-CSI-driver default classes**: Setting `snapshot.storage.kubernetes.io/is-default-class: "true"` designates a default `VolumeSnapshotClass`. Multiple defaults may coexist in a cluster _provided each targets a unique CSI driver_. When a `VolumeSnapshot` omits `volumeSnapshotClassName`, Kubernetes matches the default class whose CSI `driver` matches the source PVC's `StorageClass` driver. Defining two default classes for the _same_ CSI driver causes snapshot creation to fail.
