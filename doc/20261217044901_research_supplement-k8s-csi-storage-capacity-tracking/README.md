# Kubernetes CSIStorageCapacity Tracking (storage.k8s.io/v1)

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track F (`F373`-`F375`), Batch `21513-b283`
- **Primary Source**: https://kubernetes.io/docs/reference/kubernetes-api/storage/csi-storage-capacity-v1/
- **Secondary Source**: https://kubernetes.io/docs/reference/kubernetes-api/storage/

## 1. Overview & Motivation

`CSIStorageCapacity` (`apiVersion: storage.k8s.io/v1`) stores the result of a single CSI `GetCapacity` RPC call for a specific `StorageClass` and node topology segment. In clusters with node-local or topology-constrained storage (such as local SSDs or zonal pools), scheduling a Pod before verifying available storage capacity can bind the Pod to a node that cannot dynamically provision its requested `PersistentVolumeClaim`.

When a CSI driver opts into capacity-aware scheduling by setting `CSIDriver.spec.storageCapacity: true`, `kube-scheduler` inspects `CSIStorageCapacity` objects during node filtering to avoid selecting nodes whose accessible storage pools cannot satisfy pending volume requests.

## 2. Core API Fields (`storage.k8s.io/v1`)

| Field               | Type                        | Semantics                                                                                                                                                                                                               |
| ------------------- | --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `storageClassName`  | `string` (required)         | Name of the `StorageClass` (non-empty DNS subdomain) to which the reported capacity applies. If that `StorageClass` no longer exists, the `CSIStorageCapacity` object is obsolete and should be removed by its creator. |
| `nodeTopology`      | `LabelSelector` (immutable) | Defines which nodes have access to the reported storage. If unset, the storage is not accessible from any node. If set to an empty selector (`{}`), the storage is accessible from all nodes.                           |
| `capacity`          | `Quantity` (optional)       | Available storage capacity in bytes reported by the CSI driver's `GetCapacityResponse` (CSI spec 1.2) for the matching topology and `StorageClass` parameters.                                                          |
| `maximumVolumeSize` | `Quantity` (optional)       | Largest single volume size (CSI spec 1.4.0+) that may be requested in `CreateVolumeRequest.capacity_range.required_bytes` for the same topology and parameters.                                                         |

Example topology-scoped capacity statements represented by `CSIStorageCapacity`:

- `StorageClass "standard"` has `1234 GiB` available in `topology.kubernetes.io/zone=us-east1`.
- `StorageClass "localssd"` has `10 GiB` available on `kubernetes.io/hostname=knode-abc123`.

## 3. Scheduler Filtering & Zero-Capacity Semantics

During scheduling of Pods with unbound volumes whose `CSIDriver` enables `storageCapacity: true`, `kube-scheduler` applies a strict precedence check:

1. **Primary check (`maximumVolumeSize`)**: If `maximumVolumeSize` is set, the scheduler compares the requested size of each pending volume against `maximumVolumeSize` to filter out unsuitable nodes. This prevents false positives when total free capacity is fragmented across pools or capped per volume.
2. **Fallback check (`capacity`)**: If `maximumVolumeSize` is unset, the scheduler falls back to comparing the requested volume size against the less precise `capacity` field.
3. **Insufficient capacity default**: If both `maximumVolumeSize` and `capacity` are unset, the scheduler assumes capacity is insufficient and tries another node.

Three distinct states all imply that **no capacity is available** for a given `(topology, storageClassName)` pair:

- No `CSIStorageCapacity` object exists with a matching topology and `storageClassName`.
- A matching object exists, but `capacity` (and `maximumVolumeSize`) is unset.
- A matching object exists, but `capacity` is zero.

## 4. Operational & Spec-Gen Takeaways

- **Immutability of `nodeTopology`**: Because `nodeTopology` is immutable after creation, capacity publishers (such as `external-provisioner`) must create distinct `CSIStorageCapacity` objects per topology segment rather than mutating topology selectors in place.
- **Stale object cleanup**: Removing a `StorageClass` leaves associated `CSIStorageCapacity` objects obsolete; controllers must garbage-collect them to prevent stale metadata accumulation.
- **Fragmentation awareness**: Producers reporting both `capacity` and `maximumVolumeSize` allow `kube-scheduler` to reject oversized single-volume claims even when aggregate pool free space exceeds the claim size.
