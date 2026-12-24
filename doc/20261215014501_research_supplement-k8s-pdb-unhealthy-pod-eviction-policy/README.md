# Research Supplement: Kubernetes `PodDisruptionBudget` -- `unhealthyPodEvictionPolicy`

- **Batch**: `21513-b184` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F241`-`F243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Specifying a Disruption Budget for your Application](https://kubernetes.io/docs/tasks/run-application/configure-pdb/), the [PodDisruptionBudget v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/policy/pod-disruption-budget-v1/), and [Kubernetes 1.26: Eviction policy for unhealthy pods guarded by PDBs](https://kubernetes.io/blog/2023/01/06/unhealthy-pod-eviction-policy-for-pdbs/), detailing how `spec.unhealthyPodEvictionPolicy` (stable since Kubernetes 1.31) resolves node-drain deadlocks caused by unhealthy pods.

## 2. Policy Modes: `IfHealthyBudget` vs `AlwaysAllow` (`F241`)

- **How health is evaluated**: The PDB controller considers a pod healthy when `status.conditions` contains `type="Ready"` with `status="True"`. Pods in `status.phase="Running"` that are not yet `Ready` are classified as unhealthy.
- **`IfHealthyBudget` (default)**: Running, unhealthy pods can be evicted ONLY if the guarded application is not already disrupted (`status.currentHealthy >= status.desiredHealthy`). This protects recovering pods of an already degraded workload, but can block `kubectl drain` and cluster upgrades indefinitely if a pod stays stuck in a running-but-unready state.
- **`AlwaysAllow`**: Running, unhealthy pods are treated as already disrupted and may always be evicted regardless of whether the PDB's `minAvailable` or `maxUnavailable` threshold is currently satisfied. Healthy pods remain protected by the PDB.

## 3. Operational Pitfalls & Overlapping Selectors (`F242`)

- **Overlapping PDBs block all evictions**: If a single pod matches more than one `PodDisruptionBudget`, the Kubernetes eviction API disallows eviction of that pod entirely. Overlapping PDBs are unsupported for protecting the same pods.
- **Unrecognized policy values**: Forward-compatibility guidance in the API reference specifies that eviction clients encountering an unrecognized `unhealthyPodEvictionPolicy` enum value should disallow eviction of unhealthy pods.

## 4. Choosing the Right Policy by Workload Class (`F243`)

- **Stateless services & upgrade-friendly workloads**: Prefer `AlwaysAllow` with `maxUnavailable: 1` (or percentage budgets) so wedged/failing pods never stall automated node upgrades or autoscaler scale-downs.
- **Stateful quorum or slow-recovery workloads**: Retain `IfHealthyBudget` when evicting a recovering-but-unready pod (for example, a database replica catching up on WAL replay) would worsen recovery time or risk quorum loss.

## 5. Actionable Engineering Takeaways

1. **Set `unhealthyPodEvictionPolicy: AlwaysAllow` on stateless application PDBs**: Prevents crash-looping or unready pods from halting rolling node drains during cluster upgrades.
2. **Audit namespaces for overlapping PDB selectors**: A single accidental overlap silently converts voluntary eviction requests into hard blocks.
3. **Never set `minAvailable: 100%` or `maxUnavailable: 0` unintentionally**: Doing so disables all voluntary evictions for healthy pods even when `AlwaysAllow` is configured for unhealthy ones.

## 6. References

- [Kubernetes Docs: Specifying a Disruption Budget for your Application](https://kubernetes.io/docs/tasks/run-application/configure-pdb/)
- [Kubernetes API Reference: `PodDisruptionBudget` (`policy/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/policy/pod-disruption-budget-v1/)
- [Kubernetes Blog: Eviction policy for unhealthy pods guarded by PDBs](https://kubernetes.io/blog/2023/01/06/unhealthy-pod-eviction-policy-for-pdbs/)
