# Research Supplement: Kubernetes -- `VolumeAttributesClass` & CSI `ModifyVolume` Lifecycle

- **Batch**: `21513-b130` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F169`-`F171`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes `VolumeAttributesClass` (`storage.k8s.io/v1`), dynamic CSI volume attribute modification, and PVC reconciliation states from [Kubernetes Concepts: Volume Attributes Classes](https://kubernetes.io/docs/concepts/storage/volume-attributes-classes/), [Kubernetes API Reference: `VolumeAttributesClass` v1](https://kubernetes.io/docs/reference/kubernetes-api/storage/volume-attributes-class-v1/), and [Kubernetes API Reference: `PersistentVolumeClaim` v1](https://kubernetes.io/docs/reference/kubernetes-api/core/persistent-volume-claim-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Immutable Class Parameters & CSI `ModifyVolume`

- **Stability & Scope**: Introduced in Kubernetes v1.29, `VolumeAttributesClass` reached GA in v1.34 and is locked stable as of v1.36. It applies exclusively to Container Storage Interface (`CSI`) volumes backed by a driver implementing the CSI `ModifyVolume` API.
- **Immutability Contract**: Each `VolumeAttributesClass` specifies a `driverName` and opaque `parameters` map (for example, `iops` and `throughput`, capped at 512 keys and 256K cumulative size) passed directly to the CSI driver. While a `PersistentVolumeClaim`'s `spec.volumeAttributesClassName` is **mutable** after provisioning, the `parameters` inside an existing `VolumeAttributesClass` object are **immutable** -- administrators evolve QoS tiers by creating a new class object and updating the PVC to reference it.

### 2.2 PVC `modifyVolumeStatus` State Machine

- **Observed vs Target Class**: `PVC.status.currentVolumeAttributesClassName` records the active class applied to the volume, while `PVC.status.modifyVolumeStatus.targetVolumeAttributesClassName` tracks the class currently being reconciled.
- **Three Transition States**:
  - `Pending`: Unmet prerequisites prevent modification (for example, the referenced `VolumeAttributesClass` does not exist yet).
  - `InProgress`: The CSI `ControllerModifyVolume` operation is actively modifying the underlying storage volume.
  - `Infeasible`: The CSI driver rejected the requested parameters as invalid; operators must update `spec.volumeAttributesClassName` to a valid class to recover.

## 3. Architecture & Operational Guardrails

| Hazard                                                                   | Root Cause                                                                                      | Guardrail                                                                                                                                       |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Attempting to edit QoS parameters in place on an existing class          | `VolumeAttributesClass.parameters` is immutable after creation                                  | Create versioned/tiered classes (e.g., `silver`, `gold`) and patch `PVC.spec.volumeAttributesClassName` instead                                 |
| Stuck `Pending` or `Infeasible` PVC modification                         | Referencing a missing class name or parameters unsupported by the target CSI driver/volume type | Monitor `PVC.status.modifyVolumeStatus.status` and reconcile `currentVolumeAttributesClassName == spec.volumeAttributesClassName` in automation |
| Assuming in-tree or non-ModifyVolume drivers support dynamic IOPS tuning | `VolumeAttributesClass` requires a CSI driver implementing `ModifyVolume`                       | Verify CSI driver `ModifyVolume` capability before rolling out `VolumeAttributesClass` policies                                                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Volume Attributes Classes -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/volume-attributes-classes/)
- [`VolumeAttributesClass` v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/storage/volume-attributes-class-v1/)
- [`PersistentVolumeClaim` v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/persistent-volume-claim-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Attempting to edit QoS parameters in place on an existing class | `VolumeAttributesClass.parameters` is immutable after creation | Create versioned/tiered classes (e.g., `silver`, `gold`) and patch `PVC.spec.volumeAttributesClassName` instead |
  | Stuck `Pending` or `Infeasible` PVC modification | Referencing a missing class name or parameters unsupported by the target CSI driver/volume type | Monitor `PVC.status.modifyVolumeStatus.status` and reconcile `currentVolumeAttributesClassName == spec.volumeAttributesClassName` in automation |
  | Assuming in-tree or non-ModifyVolume drivers support dynamic IOPS tuning | `VolumeAttributesClass` requires a CSI driver implementing `ModifyVolume` | Verify CSI driver `ModifyVolume` capability before rolling out `VolumeAttributesClass` policies |
