# Research Supplement: Kubernetes Volume Populators and `dataSourceRef`

- **Batch**: `21513-b280` (`Track F`, cells `F370`-`F372`)
- **Primary Source**: Kubernetes Documentation -- Volume Populators and Data Sources (`https://kubernetes.io/docs/concepts/storage/volume-populators-and-data-sources/`)
- **Scope**: Additive, docs-only Kubernetes storage reference covering `dataSourceRef` vs. `dataSource` semantics, `AnyVolumeDataSource` custom populator controllers, and cross-namespace `ReferenceGrant` authorization.

## 1. Custom Volume Populators and `AnyVolumeDataSource`

By default, a newly provisioned `PersistentVolumeClaim` (PVC) starts empty unless cloned from an existing PVC or restored from a `VolumeSnapshot`. Kubernetes Volume Populators generalize pre-population so any CustomResourceDefinition (CRD) object can act as a volume data source via `spec.dataSourceRef` (enabled by the `AnyVolumeDataSource` feature gate, Beta since v1.24).

- A populator controller watches PVCs whose `spec.dataSourceRef` targets its registered CRD `apiGroup` and `kind`, provisions and populates the backing volume from external data, and emits lifecycle Events on the PVC.
- If no populator controller is registered for the referenced `apiGroup`/`kind`, a validation controller emits warning Events on the PVC and the PVC remains unbound (`Pending`).

## 2. `dataSource` vs. `dataSourceRef` Semantics

| Field Aspect                | `spec.dataSource` (Legacy)                                              | `spec.dataSourceRef` (Populator-Aware)                                                                                 |
| :-------------------------- | :---------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| Permitted object kinds      | Only `PersistentVolumeClaim` (core) and `VolumeSnapshot`.               | Any non-core CRD object (non-empty `apiGroup`) plus `PersistentVolumeClaim`; core objects other than PVCs are invalid. |
| Cross-namespace references  | Restricted strictly to local (same-namespace) objects.                  | Supports `namespace` field when `CrossNamespaceVolumeDataSource` is enabled.                                           |
| Backward-compatibility sync | Synced with `dataSourceRef` only for same-namespace compatible objects. | Not synced back to `dataSource` when `namespace` is specified or when referencing custom non-legacy kinds.             |

Controllers do not need to inspect both fields; `dataSourceRef` is the authoritative field for populator-aware provisioning while the mirroring exists solely for backward compatibility with older controllers.

## 3. Cross-Namespace Data Sources and `ReferenceGrant`

With `CrossNamespaceVolumeDataSource` enabled on `kube-apiserver`, `kube-controller-manager`, and `csi-provisioner` (Alpha since v1.26), a PVC may reference a data source in another namespace via `spec.dataSourceRef.namespace`. To prevent unauthorized cross-tenant data access, Kubernetes requires an explicit `ReferenceGrant` resource (from the `gateway.networking.k8s.io` Gateway API extension) in the **source** namespace permitting the requesting PVC's namespace to reference that resource kind before provisioning proceeds.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It documents upstream Kubernetes Volume Populator and `dataSourceRef` semantics for storage integration design without modifying repository code or claiming compiled verification.

| Field Aspect                | `spec.dataSource` (Legacy)                                              | `spec.dataSourceRef` (Populator-Aware)                                                                                 |
| :-------------------------- | :---------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| Permitted object kinds      | Only `PersistentVolumeClaim` (core) and `VolumeSnapshot`.               | Any non-core CRD object (non-empty `apiGroup`) plus `PersistentVolumeClaim`; core objects other than PVCs are invalid. |
| Cross-namespace references  | Restricted strictly to local (same-namespace) objects.                  | Supports `namespace` field when `CrossNamespaceVolumeDataSource` is enabled.                                           |
| Backward-compatibility sync | Synced with `dataSourceRef` only for same-namespace compatible objects. | Not synced back to `dataSource` when `namespace` is specified or when referencing custom non-legacy kinds.             |
