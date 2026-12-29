# Research Supplement: Kubernetes VolumeAttributesClass (`storage.k8s.io/v1`)

- **Batch**: `21513-b366` (`code-producer-seat`)
- **Track / Cells**: Track F (`F484`-`F486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Volume Attributes Classes_ (`storage.k8s.io/v1`) -- https://kubernetes.io/docs/concepts/storage/volume-attributes-classes/

## 1. Resource Model, Immutability, and Limits (F484)

`VolumeAttributesClass` (`apiVersion: storage.k8s.io/v1`, GA in Kubernetes v1.34 and locked stable in v1.36) decouples mutable storage performance attributes (such as `iops` and `throughput`) from immutable `StorageClass` provisioning profiles:

- **Required Fields**: Cluster-scoped object specifying `driverName` (matching the CSI driver) and an opaque string-to-string `parameters` map passed directly to the CSI driver.
- **Immutability Contract**: Parameters on an existing `VolumeAttributesClass` object are **immutable** once created. To modify a volume's attributes, an administrator defines a new class (e.g., `gold`) and the user updates `spec.volumeAttributesClassName` on the `PersistentVolumeClaim` (PVC).
- **API Validation Bounds**: At most `512` parameter keys per `VolumeAttributesClass`, non-empty keys, and a cumulative maximum size of `256 KiB` across keys and values.

## 2. CSI Controller Lifecycle and Failure States (F485)

- **Dynamic Provisioning (`external-provisioner`)**: When a PVC specifies `spec.volumeAttributesClassName` at creation time, `kubernetes-csi/external-provisioner` resolves the class and passes its `parameters` to `CreateVolume`.
- **In-Place Modification (`external-resizer`)**: When a user patches `spec.volumeAttributesClassName` on a bound PVC, `kubernetes-csi/external-resizer` invokes the CSI driver's `ControllerModifyVolume` RPC (supported only for CSI drivers implementing `ModifyVolume`).
- **Status & Rejection Handling**: Progress and failures are surfaced in `PVC.status.modifyVolumeStatus` (and `PVC.status.currentVolumeAttributesClassName`). If the CSI driver rejects incompatible or invalid parameters, `modifyVolumeStatus.status` transitions to `Infeasible`, allowing the user to revert `spec.volumeAttributesClassName` or pick a valid class.

## 3. Spec-Gen Invariants and Test Targets (F486)

- **VolumeAttributesClass Controller Test Targets**:
  1. Verify admission rejects updates to `parameters` on an existing `VolumeAttributesClass`, rejects `> 512` keys, and rejects payloads exceeding `256 KiB`.
  2. Verify updating `PVC.spec.volumeAttributesClassName` from `silver` to `gold` triggers a single `ControllerModifyVolume` call and updates `status.currentVolumeAttributesClassName` only after success.
  3. Verify a CSI driver rejection transitions `PVC.status.modifyVolumeStatus` to `Infeasible` without corrupting the bound PV's active attributes.
  4. Verify switching a PVC to a `VolumeAttributesClass` whose `driverName` does not match the bound PV's CSI driver is rejected cleanly.
