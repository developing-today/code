# Research Supplement: Kubernetes KEP-2644 -- Honor Persistent Volume Reclaim Policy

- **Batch**: `21513-b499` (`offset-producer-seat`, Track F `F661-F663`)
- **Primary Sources**:
  - Kubernetes SIG Storage, _KEP-2644: Honor Persistent Volume Reclaim Policy_ ([GitHub KEP README](https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/2644-honor-pv-reclaim-policy/README.md), [Enhancement Issue #2644](https://github.com/kubernetes/enhancements/issues/2644)).
  - Kubernetes Blog, _Kubernetes 1.23: Prevent PersistentVolume leaks when deleting out of order_ ([kubernetes.io](https://kubernetes.io/blog/2021/12/15/kubernetes-1-23-prevent-persistentvolume-leaks-when-deleting-out-of-order/)).

## 1. Problem Statement: Out-of-Order PV/PVC Deletion Leaks

In Kubernetes, a `PersistentVolume` (PV) configured with `persistentVolumeReclaimPolicy: Delete` is expected to delete its underlying storage asset in the external cloud or CSI backend once its bound `PersistentVolumeClaim` (PVC) is removed.

Historically, the reclaim policy was honored only when the PVC was deleted **before** the PV. If a user or automation deleted the PV **prior** to deleting the bound PVC:

1. Deleting the PV set `metadata.deletionTimestamp` while the PV remained protected by `kubernetes.io/pv-protection` until the PVC was gone.
2. When the PVC was subsequently deleted, the PV transitioned to `Released` and triggered a controller sync.
3. The existing `DeletionTimestamp` check assumed the volume was already under deletion and skipped invoking the storage backend's delete workflow.
4. Once `pv-protection` was removed, the PV API object disappeared while the underlying external storage volume remained leaked and billed indefinitely.

## 2. Design Details and Finalizers

KEP-2644 introduces the `HonorPVReclaimPolicy` feature gate across both `kube-controller-manager` and CSI `external-provisioner`, using deletion-protection finalizers to guarantee backend volume deletion before the PV object is removed from the API server:

- **CSI Driver volumes**: Uses the finalizer `external-provisioner.volume.kubernetes.io/finalizer`. When `shouldDelete` checks succeed on a `Released` PV whose reclaim policy is `Delete`, `external-provisioner` invokes the CSI driver's `DeleteVolume` RPC and removes the finalizer only after backend deletion succeeds.
- **In-Tree Plugin volumes**: Uses the finalizer `kubernetes.io/pv-controller`, added to newly created and existing in-tree volumes. For in-tree volumes, the controller treats the `Released` state (rather than absence of `DeletionTimestamp`) as sufficient criteria to execute the plugin delete path, removing the finalizer only after successful backend deletion.
- **Unbound PVs**: If a PV is never associated with a PVC, neither finalizer is added, preserving existing behavior where deleting an unbound PV does not trigger the reclaim workflow.
- **CSI Migration**: Designed to operate cleanly whether CSI Migration is enabled or disabled.

## 3. Graduation Lifecycle

- **Alpha (Kubernetes v1.23)**: Introduced behind the disabled-by-default `HonorPVReclaimPolicy` feature gate in `kube-controller-manager` and CSI `external-provisioner` v4.0.0+.
- **Beta (Kubernetes v1.31)**: Promoted to Beta and enabled by default (`kubernetes/kubernetes#124842`), backed by dedicated end-to-end tests (`kubernetes/kubernetes#123151`).
- **GA**: Tracked via `kubernetes/enhancements#5035`, `kubernetes/kubernetes#129583`, and `kubernetes-csi/external-provisioner#1328`.

## 4. Operational, Upgrade, and Rollback Considerations

- **Verification signal**: The presence of `external-provisioner.volume.kubernetes.io/finalizer` (CSI) or `kubernetes.io/pv-controller` (in-tree) in `pv.metadata.finalizers` confirms the feature is active on a cluster.
- **Cloud provider API calls**: Enabling the feature produces real backend `DeleteVolume` calls in out-of-order deletion scenarios that previously leaked storage.
- **Downgrade / rollback hazard**: If a cluster is rolled back to a version or configuration that disables `HonorPVReclaimPolicy` while PVs still carry `external-provisioner.volume.kubernetes.io/finalizer` or `kubernetes.io/pv-controller`, older controllers will not remove those finalizers. Operators must explicitly patch those PVs to strip the finalizers after verifying backend volume state.

## 5. References

1. _KEP-2644: Honor Persistent Volume Reclaim Policy_: https://github.com/kubernetes/enhancements/blob/master/keps/sig-storage/2644-honor-pv-reclaim-policy/README.md
2. _Kubernetes Enhancement Tracking Issue #2644_: https://github.com/kubernetes/enhancements/issues/2644
3. _Kubernetes 1.23 Blog -- Prevent PersistentVolume leaks when deleting out of order_: https://kubernetes.io/blog/2021/12/15/kubernetes-1-23-prevent-persistentvolume-leaks-when-deleting-out-of-order/
