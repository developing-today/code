# Kubernetes `CSIStorageCapacity` (`storage.k8s.io/v1`)

- **Track / Cells**: Track F (`F259`, `F260`, `F261`)
- **Batch**: `21513-b197` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Capacity-Aware Volume Scheduling

`CSIStorageCapacity` (`apiVersion: storage.k8s.io/v1`) stores the result of one CSI `GetCapacity` RPC call, describing available storage capacity for a specific `StorageClass` within a particular topology segment so `kube-scheduler` can filter nodes before binding `WaitForFirstConsumer` PersistentVolumeClaims.

## 2. Core Fields and Immutability Rules

1. **`storageClassName` (required, immutable string)**: Non-empty DNS subdomain naming the `StorageClass` to which the reported capacity applies. If that `StorageClass` is deleted, the `CSIStorageCapacity` object becomes obsolete and should be removed by its creator (typically `external-provisioner`).
2. **`nodeTopology` (`LabelSelector`, immutable)**: Identifies which cluster nodes can access the reported storage pool:
   - **Unset (`nil`)**: Storage is not accessible from **any** node in the cluster.
   - **Empty selector (`{}`)**: Storage is accessible from **all** nodes.
   - **Populated `matchLabels` / `matchExpressions`**: ANDed label requirements matching nodes in the topology segment.
3. **`maximumVolumeSize` (`Quantity`, CSI spec >= 1.4.0)**: Largest single volume size accepted in `CreateVolumeRequest.capacity_range.required_bytes` for matching topology and parameters.
4. **`capacity` (`Quantity`, CSI spec >= 1.2)**: Total available capacity in bytes for provisioning volumes (less precise than `maximumVolumeSize` when pools are fragmented).

## 3. Scheduler Fallback Semantics

When evaluating a candidate node for a PVC request:

- The scheduler first compares the requested volume size against **`maximumVolumeSize`** if set.
- If `maximumVolumeSize` is unset, it falls back to comparing against **`capacity`**.
- If **both** `maximumVolumeSize` and `capacity` are unset, the scheduler assumes capacity is **insufficient** on that topology segment and tries another node.

## 4. Primary Sources

- Kubernetes API Reference -- `CSIStorageCapacity` (`storage.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/storage/csi-storage-capacity-v1/
