# Kubernetes KEP-5004: DRA Extended Resource Requests via DRA Driver

- **Primary Source**: [Kubernetes KEP-5004](https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/5004-dra-extended-resource/README.md) and [Enhancement Tracking Issue #5004](https://github.com/kubernetes/enhancements/issues/5004) -- _DRA: Handle extended resource requests via DRA Driver_ (SIG Scheduling; feature gate `DRAExtendedResource`; promoted to Beta in Kubernetes 1.36 and GA in Kubernetes 1.37)
- **Batch / Track**: `21513-b619` / Track F (`F817-F819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

Historically, workloads requested specialized hardware such as GPUs via Kubernetes extended resources (for example, `nvidia.com/gpu: 2`), which required a node-level device plugin advertising discrete capacity on the `Node` object. KEP-5004 bridges existing extended-resource Pod manifests to Dynamic Resource Allocation (DRA) so cluster administrators can migrate from device plugins to DRA drivers without rewriting workload specs or changing the DRA driver API.

## 2. Core API and Control-Plane Design

1. **`DeviceClass.spec.extendedResourceName`**:
   - Allows cluster administrators to map a `DeviceClass` to an extended resource name.
   - Note the naming constraint mismatch handled by the API design: `DeviceClass.metadata.name` follows `IsDNS1123Subdomain` (up to 253 characters), whereas extended resource names follow `IsQualifiedName` (name part up to 63 characters).
2. **Scheduler-Created Special `ResourceClaim`**:
   - When `kube-scheduler` matches a Pod's extended resource request against a node advertising capacity via a DRA `ResourceSlice` (rather than a legacy device plugin), it runs the DRA scheduling algorithm and creates a special `ResourceClaim` recording the allocated devices without requiring semantic changes to the `ResourceClaim` API.
   - Nodes continue advertising only device-plugin-backed extended resources in `Node.status`; DRA-backed capacity is derived directly from `ResourceSlice` objects.
3. **`Pod.status.extendedResourceClaimStatus`**:
   - Records the special `ResourceClaim` and the mapping from containers (`initContainers` and regular `containers`, excluding `ephemeralContainers`) and extended resource requests to allocated DRA devices so `kubelet` can prepare and inject the devices at container startup.
4. **Resource Quota and Coexistence**:
   - Resource quota accounting covers both device-plugin-backed and DRA-backed extended resources, and existing device plugin drivers continue functioning unchanged when `DRAExtendedResource` is enabled across the API server, `kube-controller-manager`, `kube-scheduler`, and `kubelet`.

## 3. Specification and Operational Takeaways

- **Core-First Compatibility**: Keeping all translation logic inside core Kubernetes (`kube-scheduler` and `kubelet`) avoids breaking DRA driver interfaces and allows incremental workload migration.
- **Rollout Discipline**: Enabling `DRAExtendedResource` requires coordinated feature-gate activation across control-plane components and `kubelet` while preserving legacy device-plugin scheduling paths for existing workloads.
