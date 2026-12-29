# Kubernetes `VolumeAttributesClass` (`storage.k8s.io/v1`, KEP-3751)

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track F (`F301`-`F303`)
- **Batch**: `21513-b229` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Lifecycle

`StorageClass.parameters` is immutable after creation, which historically forced operators to use cloud-provider APIs out-of-band to change live volume attributes such as provisioned IOPS or throughput. `VolumeAttributesClass` (KEP-3751; alpha in Kubernetes 1.29, general availability as `storage.k8s.io/v1` in Kubernetes 1.34) introduces a cluster-scoped abstraction for mutable CSI volume attributes:

- Each `VolumeAttributesClass` declares an immutable `driverName` and driver-specific `parameters` map (e.g., `iops`, `throughput`, `type`).
- Parameters inside a given `VolumeAttributesClass` are immutable; to modify a live volume, operators define a second `VolumeAttributesClass` (for example `gold` replacing `silver`) and patch `PersistentVolumeClaim.spec.volumeAttributesClassName`.

## 2. Modification Workflow and Status Semantics

1. **Provisioning or Modification**: `spec.volumeAttributesClassName` may be set at dynamic provisioning time or updated later on a **bound** PVC.
2. **CSI Controller Reconciliation**: When `spec.volumeAttributesClassName` changes, the CSI `external-resizer` sidecar observes the PVC update and invokes the CSI driver's `ControllerModifyVolume` RPC (requiring the driver to advertise the `MODIFY_VOLUME` capability).
3. **Conflict Handling**: If `StorageClass.parameters` and `VolumeAttributesClass.parameters` conflict, the CSI driver must return an error (`INVALID_ARGUMENT`) rather than silently applying ambiguous settings.
4. **Status Verification**: A successful PVC patch only records the desired class:
   - `status.currentVolumeAttributesClassName` reports the class currently active on the underlying volume.
   - `status.modifyVolumeStatus` tracks the in-flight `ControllerModifyVolume` state (`Pending`, `InProgress`, or `Infeasible`).

## 3. Deletion Protection (`kubernetes.io/vac-protection`)

To prevent accidental deletion of classes still referenced by active volumes, `vac_finalizer_controller` attaches the `kubernetes.io/vac-protection` finalizer to any `VolumeAttributesClass` referenced by a PVC or unbound PV, removing it only after confirming via informer indexers that no PVC/PV references remain. Attempting to recreate a class with the same name while deletion is pending fails until the finalizer clears.

## 4. Operational Checklist

1. Verify both the cluster API (`storage.k8s.io/v1`) and the installed CSI driver (`MODIFY_VOLUME` capability + `external-resizer` version) before relying on live volume tuning.
2. Treat `parameters` keys and units (e.g., `iops`, `throughput` in MiB/s) as strictly CSI-driver-specific, not portable across providers.
3. Monitor `status.currentVolumeAttributesClassName` and `status.modifyVolumeStatus` rather than assuming a PVC patch took effect immediately.

## 5. Primary Sources

- Kubernetes KEP-3751 (`VolumeAttributesClass` and `ModifyVolume`): https://www.kubernetes.dev/resources/keps/3751/
- Kubernetes Blog, `VolumeAttributesClass` for Volume Modification: https://kubernetes.io/blog/2023/12/15/kubernetes-1-29-volume-attributes-class/
