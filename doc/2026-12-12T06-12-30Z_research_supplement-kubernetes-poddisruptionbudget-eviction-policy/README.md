# Track F Supplement (F61-F63): Kubernetes PodDisruptionBudget, minAvailable/maxUnavailable & unhealthyPodEvictionPolicy

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Cloud Infrastructure, Containers, Networking & Edge) -- `F61`, `F62`, `F63`
- **Created**: 2026-12-12T06:12:30Z

## 1. Scope & Motivation

Cluster upgrades, node drains, and autoscaler scale-downs trigger voluntary pod
evictions via the Eviction API. Without a `PodDisruptionBudget` (`policy/v1`),
simultaneous evictions can take down all replicas of a stateless API or break
quorum in a stateful cluster; conversely, misconfigured budgets can deadlock node
drains indefinitely when an unhealthy pod blocks eviction.

## 2. `minAvailable` vs. `maxUnavailable` Semantics (`F61`)

A `PodDisruptionBudget` accepts **only one** of `minAvailable` or `maxUnavailable`
(mutually exclusive; either an integer or a percentage):

| Field                | Eviction Condition                                                                           | Key Operational Constraint                                                                                                      |
| -------------------- | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| **`minAvailable`**   | Eviction allowed only if at least `minAvailable` selected pods remain `Ready=True` afterward | Works across multiple controllers, but a fixed integer can deadlock drains if replica count is scaled down to `<= minAvailable` |
| **`maxUnavailable`** | Eviction allowed only if at most `maxUnavailable` pods are unavailable afterward             | Requires all selected pods to share a single managing controller; scales cleanly when HPA changes replica counts                |

Setting `maxUnavailable: 0` (or `minAvailable: 100%`) blocks all voluntary
evictions and will stall cluster node drains.

Primary references:

- Kubernetes Task -- Specifying a Disruption Budget: https://kubernetes.io/docs/tasks/run-application/configure-pdb/
- Kubernetes API Reference -- `PodDisruptionBudget` (`policy/v1`): https://kubernetes.io/docs/reference/kubernetes-api/policy/pod-disruption-budget-v1/

## 3. `unhealthyPodEvictionPolicy` & Drain Deadlocks (`F62`)

Kubernetes classifies a pod as healthy only when `status.conditions` has
`type="Ready", status="True"`. When a pod is `Running` but unready (e.g., failing
readiness probes during a bad rollout), `unhealthyPodEvictionPolicy` controls
whether the Eviction API can remove it:

- **`IfHealthyBudget` (default)**: Allows evicting running-but-unready pods only
  when the guarded workload is not already disrupted (`currentHealthy >= desiredHealthy`).
  If a single-replica or degraded deployment has `currentHealthy < desiredHealthy`,
  stuck unready pods can block node drain forever.
- **`AlwaysAllow`**: Allows evicting running-but-unready pods even when the
  budget is degraded, letting drains proceed while still protecting healthy
  `Ready=True` replicas.

## 4. Infrastructure & Rollout Guidelines for ID (`F63`)

1. **Prefer `maxUnavailable: 1` (or Percentage) for HPA-Scaled Services**: Avoid
   hardcoded `minAvailable` integers that deadlock drains when replica counts drop
   to the minimum.
2. **Never Attach a PDB to Single-Replica (`replicas: 1`) Deployments with `minAvailable: 1`**:
   Either run `>= 2` replicas for availability-critical services or omit the PDB
   for non-HA dev workloads.
3. **Evaluate `unhealthyPodEvictionPolicy: AlwaysAllow` for Stateless Web Services**:
   Prevents crash-looping or probe-failing pods from wedging cluster upgrades
   while keeping healthy replicas protected by the budget.
