# Research Supplement: Kubernetes Ephemeral Volumes

- **Batch**: `21513-b346` (`code-producer-seat`)
- **Track / Cells**: Track F (`F457`-`F459`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Ephemeral Volumes_ -- https://kubernetes.io/docs/concepts/storage/ephemeral-volumes/

## 1. Ephemeral Volume Taxonomy and Lifecycle Binding (F457)

Kubernetes ephemeral volumes tie storage lifecycle strictly to the owning Pod: the volume is created when the Pod is scheduled/started and reclaimed automatically when the Pod ceases to exist. Unlike PersistentVolumeClaims created out-of-band, ephemeral volumes are declared inline in `spec.volumes`:

1. **`emptyDir`**: Initially empty directory backed by the node's local disk or RAM (`medium: Memory`, backed by `tmpfs` and charged against container memory limits). Supports `sizeLimit` for node-level ephemeral-storage eviction accounting.
2. **Read-only API-backed volumes (`configMap`, `downwardAPI`, `secret`, `projected`)**: Inject cluster configuration, pod metadata, or credentials directly into the Pod filesystem.
3. **CSI Ephemeral Volumes (`spec.volumes[*].csi`)**: Provided by CSI drivers that advertise `volumeLifecycleModes: ["Ephemeral"]` in their `CSIDriver` object. The kubelet invokes `NodePublishVolume` directly on the node without creating a `PersistentVolume` or `PersistentVolumeClaim`, making them suited for inline secrets, certificates, or local scratch drivers that do not need dynamic provisioning or capacity tracking.
4. **Generic Ephemeral Volumes (`spec.volumes[*].ephemeral`)**: Generalizes ephemeral storage to **any** storage driver supporting dynamic provisioning via `StorageClass`.

## 2. Generic Ephemeral Volume Controller Semantics (F458)

When a Pod specifies `spec.volumes[*].ephemeral.volumeClaimTemplate`, the kube-controller-manager's ephemeral-volume controller executes a deterministic lifecycle loop:

- **Deterministic PVC Naming**: Creates a `PersistentVolumeClaim` in the Pod's namespace named `<pod-name>-<volume-name>`. If a PVC with that name already exists and is **not** owned by the Pod, the controller refuses to overwrite it and blocks Pod startup rather than silently hijacking unrelated storage.
- **OwnerReference Cascade**: Sets `metadata.ownerReferences` on the generated PVC pointing to the Pod (`controller: true`, `blockOwnerDeletion: true`). When the Pod is deleted, Kubernetes garbage collection deletes the PVC, and the StorageClass `reclaimPolicy: Delete` reclaims the underlying `PersistentVolume`.
- **Full PVC Feature Surface**: Because a real PVC is created, generic ephemeral volumes inherit:
  - `StorageClass` selection, topology-aware scheduling (`volumeBindingMode: WaitForFirstConsumer`), and storage capacity tracking.
  - `ResourceQuota` and `LimitRange` enforcement in the Pod's namespace.
  - Volume snapshots, cloning (`dataSource` / `dataSourceRef`), and dynamic volume expansion.
- **Scheduling Coordination**: With `WaitForFirstConsumer`, the scheduler evaluates node topology and available storage capacity before binding the generated PVC, avoiding unschedulable cross-zone volume attachment failures.

## 3. Security, Admission, and Spec-Gen Invariants (F459)

- **Pod Security Standards (PSS) Interaction**: Under the `restricted` PSS profile, `emptyDir`, `configMap`, `downwardAPI`, `secret`, `projected`, `csi`, and `ephemeral` volumes are permitted, while raw `hostPath` volumes are disallowed.
- **Ephemeral Storage Accounting**: `emptyDir` without `medium: Memory` counts toward the Pod's `resources.limits["ephemeral-storage"]` and triggers kubelet eviction if exceeded; `emptyDir` with `medium: Memory` counts toward container `resources.limits.memory` (and cgroup OOM kills).
- **Controller & Manifest Test Targets**:
  1. Verify generic ephemeral volume PVC creation uses exact `<pod-name>-<volume-name>` naming and attaches a Pod `ownerReference`.
  2. Verify pre-existing PVC name collision (owned by another resource or unowned) prevents hijacking and emits a conflict event.
  3. Verify CSI ephemeral volume mount rejects a `CSIDriver` whose `volumeLifecycleModes` omits `Ephemeral`.
  4. Verify `emptyDir.medium: Memory` enforces container memory limits rather than disk `ephemeral-storage` limits.
- **Primary Source**: Kubernetes Documentation, *Ephemeral Volumes* -- https://kubernetes.io/docs/concepts/storage/ephemeral-volumes/
