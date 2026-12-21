# Research Supplement: Kubernetes `PodDisruptionBudget` (`policy/v1`)

- **Batch**: `21513-b235` | **Track**: `F` (`F310`-`F312`)
- **Primary Sources**:
  - [Kubernetes Docs: Specifying a Disruption Budget for your Application](https://kubernetes.io/docs/tasks/run-application/configure-pdb/)
  - [Kubernetes API Reference: PodDisruptionBudget v1](https://kubernetes.io/docs/reference/kubernetes-api/policy/pod-disruption-budget-v1/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. F310 -- Voluntary Disruption Guardrails (`minAvailable` vs. `maxUnavailable`)

A `PodDisruptionBudget` (`apiVersion: policy/v1`) bounds **voluntary disruptions** (node drains, cluster upgrades, autoscaler scale-down evictions via the Eviction API) so an application retains minimum replica availability. Involuntary disruptions (hardware failure, kernel panic, OOMKill) are outside PDB control.

- **Required Selector and Mutually Exclusive Budgets**:
  - `spec.selector` (required): Label query identifying guarded pods (`null` matches no pods; `{}` matches all pods in the namespace).
  - `spec.minAvailable` **OR** `spec.maxUnavailable` (mutually exclusive; integer or percentage string): Defines either the minimum pods that must remain available after an eviction or the maximum pods allowed to be unavailable after an eviction. Setting `maxUnavailable: 0` or `minAvailable: 100%` blocks all voluntary evictions.
- **No Overlapping PDBs**: If a single Pod matches **more than one** `PodDisruptionBudget`, the Eviction API **rejects eviction of that Pod**. Overlapping PDB selectors are unsupported except briefly during intentional migrations.

## 2. F311 -- `unhealthyPodEvictionPolicy` (`IfHealthyBudget` vs. `AlwaysAllow`)

Stable since Kubernetes 1.31 (feature gate removed), `spec.unhealthyPodEvictionPolicy` controls how the Eviction API treats running pods (`status.phase="Running"`) that are **not yet healthy** (missing `Ready=True` condition):

- **`IfHealthyBudget` (default when omitted)**: Unhealthy running pods can be evicted **only** if the guarded application is not currently disrupted (`status.currentHealthy >= status.desiredHealthy`). If a misconfigured or crash-looping workload keeps `currentHealthy < desiredHealthy`, node drains block indefinitely waiting for recovery.
- **`AlwaysAllow`**: All running-but-unhealthy pods are treated as already disrupted and **may always be evicted** regardless of whether the PDB budget is met, unblocking cluster upgrades and node drains for malfunctioning workloads while healthy pods remain protected by the PDB.
- **Unknown Policy Fail-Closed**: Eviction clients encountering an unrecognized `unhealthyPodEvictionPolicy` value SHOULD disallow eviction of unhealthy pods.

## 3. F312 -- Operational Failure Modes and Spec-Gen Invariants

- **Single-Replica Drain Deadlocks**: Pairing `replicas: 1` with `minAvailable: 1` (or `maxUnavailable: 0`) yields `status.disruptionsAllowed = 0`, permanently stalling `kubectl drain` and automated node upgrades.
- **Priority/Preemption Interaction**: Higher-priority pods can still preempt lower-priority pods even if doing so violates a PDB; PDBs are best-effort under preemption pressure.
- **Spec-Gen Invariants**: Any Kubernetes workload manifest linter or cluster-upgrade preflight checker MUST verify: (1) `minAvailable` and `maxUnavailable` are never both set, (2) zero Pods in a namespace match multiple PDB `spec.selector` queries, (3) `replicas == 1` workloads do not set `minAvailable: 1` or `maxUnavailable: 0` unless drain blocking is explicitly desired, and (4) `unhealthyPodEvictionPolicy: AlwaysAllow` is evaluated for workloads where stalled drains pose higher risk than evicting unready pods.
