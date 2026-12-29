# Research Supplement: Kubernetes Dynamic Resource Allocation (`DRA`) -- `ResourceSlice`, `DeviceClass` & `ResourceClaim`

- **Batch**: `21513-b94` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F121`-`F123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes Dynamic Resource Allocation (DRA, stable since Kubernetes v1.35) from [Dynamic Resource Allocation -- Kubernetes](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/), [How DRA Works -- Kubernetes](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/how-dra-works/), and [Allocate Devices to Workloads with DRA -- Kubernetes](https://kubernetes.io/docs/tasks/configure-pod-container/assign-resources/allocate-devices-dra/). It contrasts DRA against legacy device plugins and details the `ResourceSlice`, `DeviceClass`, `ResourceClaim`, and CDI lifecycle.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Why DRA Replaces Legacy Device Plugins

Legacy Kubernetes device plugins force per-container integer device counts, cannot share a device across Pods/containers cleanly, and lack structured attribute filtering. DRA adopts a claim-and-class model analogous to `PersistentVolumeClaim` + `StorageClass`:

- **`ResourceSlice`**: Published and updated by DRA-compatible device drivers to advertise pools of available devices, their attributes, and which nodes can access them.
- **`DeviceClass`**: Defined by device drivers or cluster administrators to categorize devices and encapsulate selection criteria (including Common Expression Language / CEL filters over device properties).
- **`ResourceClaim` & `ResourceClaimTemplate`**: Created by workload operators to request specific device configurations within a `DeviceClass`. When a workload references a `ResourceClaimTemplate`, the control plane's `resourceclaim-controller` automatically creates per-Pod `ResourceClaim` objects.
- **Container Device Interface (CDI)**: Once the scheduler matches a claim to a device in an eligible `ResourceSlice`, the DRA driver configures the device and attaches it to containers via CDI.

### 2.2 Scheduling & Availability Semantics

- **Missing Claim Blocks Deployment**: If a Pod references a named `ResourceClaim` that does not exist in the cluster, the Pod will not deploy until the claim exists.
- **Node Eligibility**: During `ResourceSlice` filtering, Kubernetes ensures that nodes able to access the matched device are also eligible to run the Pod.
- **Pending on Contention**: If a required device is currently allocated to another Pod, even a higher-priority Pod remains `Pending` until the conflicting Pod terminates or is deleted and the device becomes available.
- **Locked Feature Gate**: As of Kubernetes v1.35, `DynamicResourceAllocation` is GA and locked on (explicitly disabling the gate is ignored without error).

## 3. Cluster & Workload Guardrails

| Hazard                                                     | Root Cause                                                                 | Guardrail                                                                                                         |
| ---------------------------------------------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Pods stuck `Pending` on named `ResourceClaim`              | Referenced `ResourceClaim` was never created or lives in another namespace | Prefer `ResourceClaimTemplate` for per-Pod lifecycles; validate standalone `ResourceClaim` existence in manifests |
| High-priority workload blocked waiting for GPU/accelerator | Conflicting Pod still holds the DRA allocation                             | Plan explicit drain/eviction policies or budget spare device capacity for priority workloads                      |
| RBAC denial when discovering available device attributes   | Workload operators lack `get`/`list` permission on `DeviceClass`           | Grant read-only `DeviceClass` visibility to workload namespaces so teams can author valid CEL filters             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Dynamic Resource Allocation -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/)
- [How DRA Works -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/how-dra-works/)
- [Allocate Devices to Workloads with DRA -- Kubernetes Documentation](https://kubernetes.io/docs/tasks/configure-pod-container/assign-resources/allocate-devices-dra/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Pods stuck `Pending` on named `ResourceClaim` | Referenced `ResourceClaim` was never created or lives in another namespace | Prefer `ResourceClaimTemplate` for per-Pod lifecycles; validate standalone `ResourceClaim` existence in manifests |
  | High-priority workload blocked waiting for GPU/accelerator | Conflicting Pod still holds the DRA allocation | Plan explicit drain/eviction policies or budget spare device capacity for priority workloads |
  | RBAC denial when discovering available device attributes | Workload operators lack `get`/`list` permission on `DeviceClass` | Grant read-only `DeviceClass` visibility to workload namespaces so teams can author valid CEL filters |
