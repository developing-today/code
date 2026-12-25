# Research Supplement: Kubernetes KEP-3476 -- Volume Group Snapshot

- **Batch / Seat**: `21513-b451` (`offset-producer-seat`)
- **Cells**: `F598-F600` (Track F -- Kubernetes Enhancements & Storage)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [KEP-3476: Volume Group Snapshot](https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/3476-volume-group-snapshot/README.md) (Kubernetes SIG Storage)

## 1. Motivation & Scope

Stateful workloads frequently stripe data and write-ahead logs across multiple PersistentVolumeClaims (PVCs). Taking independent per-volume snapshots at slightly different timestamps yields an inconsistent recovery point. KEP-3476 introduces an out-of-tree Kubernetes API (`VolumeGroupSnapshot`, `VolumeGroupSnapshotContent`, `VolumeGroupSnapshotClass`) backed by CSI drivers to capture crash-consistent snapshots across multiple PVCs selected by a label selector.

Explicit non-goals include generic multi-volume group management, cross-volume replication groups, or volume placement scheduling.

## 2. Lifecycle, Ownership & Deletion Semantics

1. **Creation & Naming**:
   - The controller resolves PVCs matching the `VolumeGroupSnapshot` label selector and invokes the CSI driver's group snapshot RPC (requiring the `CREATE_DELETE_GET_VOLUME_GROUP_SNAPSHOT` CSI capability).
   - Individual `VolumeSnapshot` objects are created for each member volume using a deterministic name format incorporating a hash of the `VolumeGroupSnapshot` UUID and volume handle, with the `VolumeGroupSnapshot` recorded as an `OwnerReference`.
2. **Finalizer Protection & Atomic Group Deletion**:
   - Finalizers prevent deleting an individual `VolumeSnapshot` while it belongs to a `VolumeGroupSnapshot`; `DeleteSnapshot` on a single member snapshot is disallowed.
   - Deleting the `VolumeGroupSnapshot` invokes `DeleteVolumeGroupSnapshot` on the CSI driver (never per-member `DeleteSnapshot`). Once the CSI driver confirms group deletion, the controller clears finalizers and deletes the member `VolumeSnapshot` and `VolumeSnapshotContent` objects.
   - Both `snapshot-controller` and the `csi-snapshotter` sidecar skip standalone deletion handling for snapshots belonging to a group.

## 3. Feature Gating, Upgrades & Observability

- **Feature Gate**: Originally gated by `--enable-volume-group-snapshot`, transitioned to the `VolumeGroupSnapshot` feature gate in Beta; enabling/disabling affects only the out-of-tree snapshot controller and CSI sidecars without control-plane downtime or node reprovisioning.
- **Metrics**: `csi_sidecar_operations_seconds` (labeled with `grpc_status_code`) tracks CSI sidecar create/delete group snapshot latency and success rates, alongside snapshot-controller group operation metrics.

## 4. Engineering Takeaways for `developing-today/code`

- Enforce **group-level ownership and finalizer guards** whenever multi-resource snapshots or checkpoints must remain mutually consistent, blocking partial member deletion until the parent group lifecycle completes.
- Emit per-operation latency and status-code metrics (`grpc_status_code`) around external storage RPCs so degradation below target SLOs is immediately observable.
