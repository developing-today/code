# Kubernetes CSINode (`storage.k8s.io/v1`)

- **Track / Cells**: Track F (`F256`, `F257`, `F258`)
- **Batch**: `21513-b195` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Lifecycle

`CSINode` (`apiVersion: storage.k8s.io/v1`, REST path `/apis/storage.k8s.io/v1/csinodes/{name}`) stores information about all Container Storage Interface (CSI) drivers installed on a Kubernetes node:

- A `CSINode` object shares the **exact same name** as its corresponding `Node` and carries an **`OwnerReference`** pointing to that `Node` so garbage collection removes it when the node is deleted.
- If a `CSINode` object is absent for a node, either no CSI drivers are registered on that node or the kubelet is too old to create the object.

## 2. `spec.drivers[]` (`CSINodeDriver`) Fields

Each entry in `spec.drivers` describes one CSI driver registered on the node:

1. **`name` (required string)**: The CSI driver name, which MUST match the value returned by the driver's CSI `GetPluginName()` RPC.
2. **`nodeID` (required string)**: The node identifier from the storage system's point of view (e.g., `"nodeA"` when Kubernetes names the node `"node1"`), allowing the attach/detach controller to address the node in storage-backend terms.
3. **`topologyKeys` (string array)**: The list of topology label keys understood by the driver on this node (e.g., `"company.com/zone"`, `"company.com/region"`). During topology-aware dynamic provisioning, Kubernetes reads the matching label values from the `Node` object and passes them back to the CSI driver. Different nodes may advertise different `topologyKeys`, or an empty list if topology is unsupported.
4. **`allocatable.count` (`VolumeNodeResources`, integer)**: Maximum number of **unique volumes** managed by this CSI driver that can be used concurrently on the node for scheduling.
   - A volume that is both attached and mounted on a node counts **once**, not twice.
   - A unique volume shared by multiple pods on the same node also counts **once**.
   - If omitted, the supported number of volumes for that driver on the node is treated as **unbounded**.

## 3. Primary Sources

- Kubernetes API Reference -- `CSINode` (`storage.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/storage/csi-node-v1/
