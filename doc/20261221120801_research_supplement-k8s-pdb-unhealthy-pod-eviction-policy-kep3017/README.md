# Research Supplement: Kubernetes KEP-3017 -- Unhealthy Pod Eviction Policy for PDBs

- **Track / Cells**: Track F (`F649-F651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - _KEP-3017: Unhealthy Pod Eviction Policy for PDBs_, SIG Apps, <https://github.com/kubernetes/enhancements/blob/master/keps/sig-apps/3017-pod-healthy-policy-for-pdb/README.md>
  - Tracking issue: <https://github.com/kubernetes/enhancements/issues/3017>
- **Feature Gate**: `PDBUnhealthyPodEvictionPolicy` (Beta default `true` in Kubernetes 1.27)

## 1. Problem Statement

Historically, a `PodDisruptionBudget` (PDB) with `disruptionsAllowed == 0` blocked eviction of _any_ matching pod that was in the `Running` phase -- even pods whose readiness probe was failing (`Running`, `Ready=False`). During cluster upgrades or node drains, a single misconfigured, crash-looping, or wedged `Running` pod guarded by a PDB could stall `kubectl drain` indefinitely, because the eviction API refused to evict the unhealthy pod while healthy capacity was below the PDB threshold.

## 2. API Design (`spec.unhealthyPodEvictionPolicy`)

KEP-3017 adds an optional enum field `spec.unhealthyPodEvictionPolicy` (`*UnhealthyPodEvictionPolicyType`) to `policy/v1` `PodDisruptionBudget` with two policies:

1. **`IfHealthyBudget`** (default when unset):
   - Unhealthy pods (`Running` phase, `Ready=False`) may be evicted only if the application is otherwise healthy -- specifically when `currentHealthy >= desiredHealthy` (and `desiredHealthy > 0`), or when `disruptionsAllowed > 0`.
   - Protects already-degraded applications from losing pods that might be transiently unready during recovery.
2. **`AlwaysAllow`**:
   - Unhealthy pods (`Running` phase, `Ready=False`) are always eligible for eviction regardless of `disruptionsAllowed`, allowing node drains and cluster upgrades to proceed even when a workload is stuck in an unhealthy state.
   - Healthy pods (`Ready=True`) remain strictly protected by `minAvailable` / `maxUnavailable` as before.

## 3. Operational Semantics and Edge Cases

- **Non-Running Pods**: Pods in `Pending`, `Succeeded`, or `Failed` phases were already evictable without consuming PDB disruption budget; KEP-3017 specifically governs `Running` pods that fail readiness checks.
- **No Disruption Budget Decrement on Unhealthy Eviction**: Evicting an unhealthy pod under `AlwaysAllow` (or `IfHealthyBudget` when healthy budget is met) does not consume budget needed to protect healthy replicas, though the PDB controller still tracks `disruptedPods` during termination.
- **Rollout Guidance**: Single-replica or strict-quorum workloads that can deadlock node drains when a pod fails readiness benefit from `AlwaysAllow`; stateful workloads where an unready pod may be actively catching up replication logs should retain `IfHealthyBudget`.
