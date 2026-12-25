# Kubernetes `VolumeAttachment` (`storage.k8s.io/v1`) Reconciliation

- **Track / Cells**: Track F (`F253`, `F254`, `F255`)
- **Batch**: `21513-b193` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role in the CSI Storage Lifecycle

`VolumeAttachment` (`apiVersion: storage.k8s.io/v1`) is a **cluster-scoped (non-namespaced)** Kubernetes API object that captures the control plane's intent to attach or detach a specific volume to or from a specific node.

- **Producer and consumer**: The kube-controller-manager's attach/detach controller creates `VolumeAttachment` objects when a pod referencing an attachable CSI `PersistentVolume` is scheduled onto a node (provided the driver's `CSIDriver` object has `attachRequired: true`). The CSI `external-attacher` sidecar watches `VolumeAttachment` objects matching its driver name and invokes `ControllerPublishVolume` / `ControllerUnpublishVolume` against the storage backend.

## 2. Spec and Status Contract

- **`spec` fields**:
  - `attacher` (string, required): The CSI driver name returned by `GetPluginName()` that MUST handle the attachment request.
  - `nodeName` (string, required): The target Kubernetes node name.
  - `source` (`VolumeAttachmentSource`, required): Identifies the volume to attach (currently `persistentVolumeName`, or `inlineVolumeSpec` for migrated in-tree volumes; exactly one member is set).
- **`status` fields** (updated exclusively by `external-attacher`):
  - `attached` (boolean, required): Indicates whether the volume is successfully attached to `nodeName`.
  - `attachmentMetadata` (map of string to string): Opaque publish context returned by `ControllerPublishVolume` and forwarded to the node's kubelet for subsequent `WaitForAttach` and `NodeStageVolume` / `NodePublishVolume` mount calls.
  - `attachError` and `detachError` (`VolumeError`): Record the last failure `time`, human-readable `message` (which may be logged and must omit sensitive data), and optional numeric gRPC `errorCode` (when the `MutableCSINodeAllocatableCount` feature gate is enabled).

## 3. Operational Debugging Patterns

- **Multi-Attach stalls**: When a `ReadWriteOnce` volume remains attached to a failed or cordoned node, inspecting `kubectl get volumeattachments` reveals the stale `VolumeAttachment` object blocking reattachment on the replacement node until the old node cleanly detaches or is fenced.
- **API validation**: Kubernetes 1.23+ defaults `fieldValidation` to `Strict`, rejecting unknown or duplicate fields on `VolumeAttachment` writes with `BadRequest`.

## 4. Primary Sources

- Kubernetes API Reference (`VolumeAttachment` `storage.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/storage/volume-attachment-v1/
