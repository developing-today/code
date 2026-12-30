# Research Supplement: Kubernetes KEP-5729 -- DRA ResourceClaim Support for Workloads

- **Batch**: `21513-b611` (`Track F`, cells `F808-F810`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**:
  - Kubernetes KEP-5729: DRA: ResourceClaim Support for Workloads -- https://www.kubernetes.dev/resources/keps/5729/

## 1. Motivation and Workload API Integration

In Kubernetes Dynamic Resource Allocation (DRA), a `ResourceSlice` can represent nested topological units (from a single host to a datacenter fabric domain). Coordinating large multi-Pod workloads that share one `ResourceClaim` requires tying `ResourceClaimTemplate` lifecycles to the `Workload` API's `PodGroup` abstraction rather than individual Pods.

KEP-5729 adds `spec.podGroupTemplates[].resourceClaims` to `PodGroupTemplate`, modeled on the existing `Pod.spec.resourceClaims` API:

- Each referenced `ResourceClaimTemplate` replicates into at most one generated `ResourceClaim` per `PodGroup`.
- To consume a `PodGroup`-reserved claim, a Pod's `spec.resourceClaims` entry must exactly match the `PodGroup` entry on `name`, `resourceClaimName`, and `resourceClaimTemplateName`. Non-matching Pod claim entries fall back to per-Pod reservation and template generation.

## 2. Allocation, Sharing, and `status.reservedFor` Consumers

Devices are allocated to a `ResourceClaim` when the first referencing Pod is scheduled; subsequent Pods in the group share the allocation. Three control-plane and node components read `status.reservedFor`:

1. **kubelet**: verifies that a Pod is listed in `status.reservedFor` before starting containers that consume the claim.
2. **DRA scheduler plugin**: inspects `status.reservedFor` in `PostFilter` to identify claims with zero or one consumer eligible for deallocation.
3. **`device_taint_eviction` controller**: uses `status.reservedFor` to locate Pods that must be evicted when an allocated device becomes tainted without a matching toleration.

## 3. Lifecycle Cleanup and Observability

When Pods finish or are deleted, the `ResourceClaim` controller removes them from `status.reservedFor`, deallocates devices once no consumers remain, and removes the claim's finalizer so Kubernetes garbage collection deletes the `PodGroup`-owned claim when the `PodGroup` is deleted. Operational regressions surface via increases in `scheduler_pending_pods` and `workqueue_retries_total{name="resource_claim"}`.
