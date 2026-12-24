# Research Supplement: Kubernetes Device Plugins -- gRPC Lifecycle, Restarts & Topology Integration

- **Batch**: `21513-b177` (`code-producer-seat`)
- **Track / Cells**: Track F (`F232`-`F234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Device Plugins](https://kubernetes.io/docs/concepts/extend-kubernetes/compute-storage-net/device-plugins/), covering the kubelet gRPC registration handshake, `Allocate` container modifications and CDI integration, kubelet-restart socket-inode handling, and `TopologyInfo` + `PodResourcesLister` observability.

## 2. gRPC Registration & `Allocate` Lifecycle (`F232`)

- **Unix-socket registration**: Kubelet exposes a `Registration` gRPC service (`rpc Register(RegisterRequest) returns (Empty)`) on host Unix socket `/var/lib/kubelet/device-plugins/kubelet.sock`. After registration, kubelet always calls `GetDevicePluginOptions()` first to discover which optional plugin RPCs are implemented before invoking them.
- **Container allocation & CDI**: When a pod requests a plugin-advertised extended resource, kubelet calls `Allocate` and passes the returned `ContainerAllocateResponse` objects (environment variables, mounts, device specs, annotations, or fully-qualified CDI device names) to the container runtime. CDI device name processing (`DevicePluginCDIDevices`) graduated from alpha (v1.28) to beta (v1.29) and GA in later releases.
- **Topology Manager integration**: Stable since Kubernetes v1.27, the Device Plugin API includes a `TopologyInfo` struct so plugins advertise NUMA node affinity for hardware accelerators (GPUs, NICs, FPGAs) to kubelet's Topology Manager.

## 3. Handling Kubelet Restarts & Directory Mounts (`F233`)

- **Why you MUST mount the directory, not the socket file**: When a new kubelet instance starts, it deletes all existing Unix sockets under the hardcoded `/var/lib/kubelet/device-plugins` directory and creates a fresh `kubelet.sock`. Because container mounts bind by inode, mounting the socket file directly leaves a DaemonSet pod pointing at a dead inode after a kubelet restart, whereas mounting the `/var/lib/kubelet/device-plugins` directory preserves access to the recreated socket.
- **Re-registration loop**: Production device plugins watch for deletion of their own Unix socket under `/var/lib/kubelet/device-plugins` and automatically re-register with the restarted kubelet.

## 4. Monitoring via `PodResourcesLister` & API Upgrades (`F234`)

- **In-use device discovery**: Kubelet serves a `PodResourcesLister` gRPC endpoint on `/var/lib/kubelet/pod-resources/kubelet.sock` allowing monitoring DaemonSets to inspect allocated devices, NUMA memory/hugepages per container, and Dynamic Resource Allocation (`ResourceClaim`) allocations (enabled by default starting in Kubernetes v1.34).
- **Rolling API version upgrades**: When upgrading nodes to a Kubernetes release with a newer Device Plugin API version, upgrade the device plugin DaemonSet first so it serves both the old and new API versions concurrently during the node rollout.

## 5. Actionable Engineering Takeaways

1. **Always mount `/var/lib/kubelet/device-plugins` as a directory volume in DaemonSets**: Avoids stale-inode breakage across kubelet restarts.
2. **Implement socket-deletion watchers for automatic re-registration**: Prevents nodes from advertising zero GPUs/accelerators after kubelet restarts.
3. **Populate `TopologyInfo` for PCIe/NUMA-attached hardware**: Enables Topology Manager to co-locate CPUs, memory, and hardware devices on the same NUMA node.

## 6. References

- [Kubernetes Documentation: Device Plugins](https://kubernetes.io/docs/concepts/extend-kubernetes/compute-storage-net/device-plugins/)
