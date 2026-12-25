# Research Supplement: Kubernetes Volume Snapshots

- **Batch**: `21513-b348` (`code-producer-seat`)
- **Track / Cells**: Track F (`F460`-`F462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Volume Snapshots_ -- https://kubernetes.io/docs/concepts/storage/volume-snapshots/

## 1. Three-Resource CSI Snapshot API Architecture (F460)

Kubernetes Volume Snapshots (`snapshot.storage.k8s.io/v1`) mirror the `PVC`/`PV`/`StorageClass` separation of concerns for point-in-time CSI volume backups:

1. **`VolumeSnapshotClass` (Cluster-Scoped)**: Admin-defined template naming the CSI `driver`, opaque driver `parameters`, and mandatory `deletionPolicy` (`Delete` or `Retain`). Supports a default class annotation (`snapshot.storage.k8s.io/is-default-class: "true"`).
2. **`VolumeSnapshot` (Namespaced)**: User request to create a snapshot from either a live `PersistentVolumeClaim` (`spec.source.persistentVolumeClaimName`, dynamic provisioning) or a pre-existing `VolumeSnapshotContent` (`spec.source.volumeSnapshotContentName`, static binding).
3. **`VolumeSnapshotContent` (Cluster-Scoped)**: Represents the actual backend storage snapshot handle (`status.snapshotHandle`, `status.restoreSize`, `status.creationTime`, `status.readyToUse`) bound 1-to-1 to a `VolumeSnapshot` via `spec.volumeSnapshotRef`.

The API is delivered via CRDs and two controllers: the cluster-wide `snapshot-controller` (managing binding and lifecycle between `VolumeSnapshot` and `VolumeSnapshotContent`) and the per-driver `csi-snapshotter` sidecar (invoking CSI `CreateSnapshot` / `DeleteSnapshot` RPCs).

## 2. Dynamic Provisioning, Deletion Policy, and Restore Semantics (F461)

### Dynamic Provisioning & Readiness

When a user creates a `VolumeSnapshot` referencing a bound `PVC`:

- `snapshot-controller` creates a `VolumeSnapshotContent` with `spec.source.volumeHandle` copied from the PVC's bound `PV`.
- `csi-snapshotter` calls CSI `CreateSnapshot` and populates `status.snapshotHandle`, `status.creationTime`, `status.restoreSize`, and `status.readyToUse: true`.
- `snapshot-controller` mirrors `readyToUse: true` and `restoreSize` onto the `VolumeSnapshot.status`. A snapshot MUST NOT be used as a restore source until `readyToUse == true`.

### Deletion Policy (`Delete` vs. `Retain`) and Finalizers

- **`deletionPolicy: Delete`**: Deleting the `VolumeSnapshot` deletes both the `VolumeSnapshotContent` object and the underlying storage-system snapshot via CSI `DeleteSnapshot`.
- **`deletionPolicy: Retain`**: Deleting the `VolumeSnapshot` leaves both the `VolumeSnapshotContent` and the physical backend snapshot intact for manual recovery or re-import.
- **Protection Finalizers**: `snapshot.storage.kubernetes.io/volumesnapshot-as-source-protection` and `volumesnapshot-bound-protection` prevent orphaned backend snapshots or premature deletion while a PVC restore is in progress.

### Restoring a Snapshot into a New PVC

A user provisions a new `PersistentVolumeClaim` referencing `spec.dataSource` (with `apiGroup: snapshot.storage.k8s.io`, `kind: VolumeSnapshot`, `name: <snap>`). The requested PVC storage size MUST be at least `VolumeSnapshot.status.restoreSize`, and the target `StorageClass` driver must match the snapshot's CSI driver.

## 3. Operational Caveats and Spec-Gen Invariants (F462)

- **Crash-Consistency vs. Application-Consistency**: CSI `CreateSnapshot` captures block-level crash-consistent state; databases require application-level quiesce/flush hooks (or WAL archiving) to guarantee transactional consistency.
- **Cross-Namespace Restriction**: `spec.dataSource` only references `VolumeSnapshot` objects in the **same namespace** as the new `PVC` (cross-namespace restores require explicit static re-binding or alpha/beta `ReferenceGrant` patterns).
- **Controller & Manifest Test Targets**:
  1. Verify a `VolumeSnapshot` cannot specify both `persistentVolumeClaimName` and `volumeSnapshotContentName` simultaneously (mutually exclusive `source`).
  2. Verify `VolumeSnapshotContent` retains backend snapshot on `VolumeSnapshot` deletion when `deletionPolicy: Retain`, and triggers CSI `DeleteSnapshot` when `deletionPolicy: Delete`.
  3. Verify PVC restore rejects requests where `spec.resources.requests.storage < VolumeSnapshot.status.restoreSize`.
  4. Verify restore blocks until `VolumeSnapshot.status.readyToUse == true`.
- **Primary Source**: Kubernetes Documentation, _Volume Snapshots_ -- https://kubernetes.io/docs/concepts/storage/volume-snapshots/
