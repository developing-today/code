# Research Supplement: Kubernetes `CSIDriver` (`storage.k8s.io/v1`) -- Attach, Mount Context, & `fsGroupPolicy`

- **Batch**: `21513-b190` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F250`-`F252`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Kubernetes `CSIDriver` v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/storage/csi-driver-v1/), the [Kubernetes CSI Developer Documentation for `CSIDriver`](https://kubernetes-csi.github.io/docs/csi-driver-object.html), and the [KubeSpec `CSIDriver` (`storage.k8s.io/v1`) schema](https://kubespec.dev/kubernetes/storage.k8s.io/v1/CSIDriver), detailing how cluster-scoped `CSIDriver` objects customize volume attach, mount, permission, and token-plumbing behavior.

## 2. Skip-Attach (`attachRequired`) & Lifecycle Modes (`F250`)

- **`attachRequired` (immutable, default `true`)**: Controls whether the Kubernetes attach/detach controller creates `VolumeAttachment` objects and waits for `ControllerPublishVolume` before mounting. Setting `attachRequired: false` skips the attach step for drivers that do not need controller-side block attachment (such as NFS, host-local, or ephemeral inline drivers), cutting pod startup latency.
- **`volumeLifecycleModes` (default `["Persistent"]`)**: Declares whether the driver supports standard PV/PVC volumes (`Persistent`), inline ephemeral CSI volumes (`Ephemeral`), or both. Drivers supporting both modes rely on `csi.storage.k8s.io/ephemeral` in `VolumeContext` to distinguish requests.

## 3. Mount Context: `podInfoOnMount`, `tokenRequests`, & `requiresRepublish` (`F251`)

- **`podInfoOnMount` (default `false`, mutable since Kubernetes 1.29)**: When `true`, kubelet passes pod identity attributes (`csi.storage.k8s.io/pod.name`, `pod.namespace`, `pod.uid`, and `serviceAccount.name`) in `VolumeContext` on `NodePublishVolume()` calls.
- **`tokenRequests` & `requiresRepublish`**: Declaring `tokenRequests` with distinct audiences instructs kubelet to plumb bound service account tokens (`csi.storage.k8s.io/serviceAccount.tokens`, with RFC3339 `expirationTimestamp`) into `NodePublishVolume()`. Pairing this with `requiresRepublish: true` tells kubelet to periodically re-invoke `NodePublishVolume()` so the driver can refresh expiring tokens or updated mounted content.

## 4. Permission Control (`fsGroupPolicy`) & Scheduling Safeguards (`F252`)

- **`fsGroupPolicy` (mutable since Kubernetes 1.29)**: Governs whether kubelet modifies volume ownership and permissions to match a Pod's `fsGroup`:
  - `ReadWriteOnceWithFSType` (default): Applies `fsGroup` only when `fsType` is defined and the PV's `accessModes` includes `ReadWriteOnce`.
  - `File`: Allows `fsGroup` ownership/permission changes regardless of `fsType` or access mode.
  - `None`: Disables kubelet `fsGroup` modifications completely for drivers that do not support chmod/chown.
- **Capacity & scheduling hooks**: `storageCapacity: true` enables CSI storage capacity tracking (`CSIStorageCapacity`) during scheduling, and `preventPodSchedulingIfMissing` prevents pods from scheduling onto nodes where the CSI driver is absent.

## 5. Actionable Engineering Takeaways

1. **Set `attachRequired: false` on network-file or inline-ephemeral CSI drivers**: Eliminates unnecessary `VolumeAttachment` API churn and speeds up pod startup.
2. **Choose `fsGroupPolicy: None` for object/virtual CSI mounts that reject `chown`**: Prevents pod startup failures or slow recursive `chown` walks on large shared filesystems.
3. **Pair `tokenRequests` with `requiresRepublish: true` for short-lived identity-backed CSI mounts**: Ensures bound tokens are rotated smoothly before expiration without restarting workload pods.

## 6. References

- [Kubernetes API Reference: `CSIDriver` (`storage.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/storage/csi-driver-v1/)
- [Kubernetes CSI Developer Documentation: `CSIDriver` Object](https://kubernetes-csi.github.io/docs/csi-driver-object.html)
- [KubeSpec: `CSIDriver` (`storage.k8s.io/v1`) Field Reference](https://kubespec.dev/kubernetes/storage.k8s.io/v1/CSIDriver)
