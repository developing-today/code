# Research Supplement: Kubernetes `StorageClass` -- `WaitForFirstConsumer`, Reclaim Policies & Expansion

- **Batch**: `21513-b112` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F145`-`F147`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes dynamic PersistentVolume provisioning semantics in `storage.k8s.io/v1` `StorageClass` objects -- specifically `volumeBindingMode`, `reclaimPolicy`, `allowVolumeExpansion`, and `allowedTopologies` -- from [Storage Classes -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/storage-classes/) and the [Kubernetes `StorageClass` v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/storage/storage-class-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `volumeBindingMode`: `Immediate` vs `WaitForFirstConsumer`

- **`Immediate` (Default)**: Provisions and binds a PersistentVolume as soon as the PersistentVolumeClaim (PVC) is created, before any Pod referencing it exists. On multi-zone clusters with zonal block storage (such as cloud block volumes restricted to one availability zone), `Immediate` can provision a volume in a zone that conflicts with the Pod's node affinity, taints, or resource constraints (`volume node affinity conflict`).
- **`WaitForFirstConsumer`**: Delays volume provisioning and binding until the first Pod referencing the PVC is scheduled. The scheduler first selects a node satisfying all Pod constraints and then provisions the volume in a matching topology.

### 2.2 Lifecycle & Capacity Fields

- **`reclaimPolicy`**: Controls what happens to dynamically provisioned PersistentVolumes when their bound PVC is deleted. Defaults to **`Delete`** (automatically removing the PV and underlying storage asset); **`Retain`** transitions the PV to `Released` so an administrator can inspect, back up, or manually reclaim it.
- **`allowVolumeExpansion`**: Boolean enabling PVCs in this class to request larger storage capacities when supported by the CSI driver.
- **`allowedTopologies`**: Optional list of `TopologySelectorTerm` requirements restricting the node topologies where volumes may be dynamically provisioned.
- **Cluster-Scoped & Default Class**: `StorageClass` resources are non-namespaced; administrators designate a default class via the `storageclass.kubernetes.io/is-default-class: "true"` annotation for PVCs that omit `storageClassName`.

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                       | Guardrail                                                                                                  |
| --------------------------------------------------------- | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Pods stuck `Pending` with `volume node affinity conflict` | Multi-zone cluster uses `volumeBindingMode: Immediate` with zonal block storage  | Set `volumeBindingMode: WaitForFirstConsumer` on all zonal/topology-constrained `StorageClass` definitions |
| Accidental permanent data loss on PVC deletion            | Dynamically provisioned PVs inherit default `reclaimPolicy: Delete`              | Set `reclaimPolicy: Retain` on database and stateful production `StorageClass` profiles                    |
| Inability to grow full volumes online                     | `allowVolumeExpansion` omitted (defaults to `false`) on immutable `StorageClass` | Explicitly enable `allowVolumeExpansion: true` when defining CSI-backed classes                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Storage Classes -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/storage/storage-classes/)
- [`StorageClass` v1 API Reference -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/storage/storage-class-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Pods stuck `Pending` with `volume node affinity conflict` | Multi-zone cluster uses `volumeBindingMode: Immediate` with zonal block storage | Set `volumeBindingMode: WaitForFirstConsumer` on all zonal/topology-constrained `StorageClass` definitions |
  | Accidental permanent data loss on PVC deletion | Dynamically provisioned PVs inherit default `reclaimPolicy: Delete` | Set `reclaimPolicy: Retain` on database and stateful production `StorageClass` profiles |
  | Inability to grow full volumes online | `allowVolumeExpansion` omitted (defaults to `false`) on immutable `StorageClass` | Explicitly enable `allowVolumeExpansion: true` when defining CSI-backed classes |
