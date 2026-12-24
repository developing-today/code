# Kubernetes Pod `readinessGates` and Custom `PodConditions`

- **Batch**: `21513-b294` (`Track F`, cells `F388`-`F390`)
- **Primary Sources**:
  - [Pod Conditions -- Kubernetes](https://kubernetes.io/docs/concepts/workloads/pods/pod-condition/)
  - [Pod Lifecycle -- Kubernetes](https://kubernetes.io/docs/concepts/workloads/pods/pod-lifecycle/)

## 1. Standard Pod Condition Progression (F388)

A Pod's `status.conditions` array records independent health checkpoints (`type`, `status` in `True`/`False`/`Unknown`, `lastProbeTime`, `lastTransitionTime`, `reason`, `message`). Roughly in lifecycle order, the kubelet manages:

1. `PodScheduled`: Pod has been bound to a node.
2. `PodReadyToStartContainers`: Pod sandbox and CNI networking are configured.
3. `Initialized`: All init containers have succeeded (or set immediately if none exist).
4. `ContainersReady`: All containers pass their configured readiness probes.
5. `Ready`: Pod is eligible to serve traffic and be included in matching Service endpoints.

## 2. Injecting External Readiness Signals via `readinessGates` (F389)

`spec.readinessGates` lets operators or external controllers add custom condition types that the kubelet evaluates alongside `ContainersReady` before setting `Ready: True`:

- **Dual requirement**: A Pod with `readinessGates` becomes `Ready: True` only when **both** (a) all containers are ready (`ContainersReady: True`) **and** (b) every condition named in `spec.readinessGates` exists in `status.conditions` with `status: "True"`.
- **Fail-closed default**: If a declared readiness gate condition is missing from `status.conditions`, Kubernetes defaults its evaluated status to `"False"`.
- **Diagnostic reason**: When containers are ready but at least one readiness gate is missing or `"False"`, the kubelet sets `Ready` to `status: "False"` with `reason: ReadinessGatesNotReady`, keeping the Pod out of Service load-balancing pools.

## 3. Controller Patching & Operational Patterns (F390)

- **Status subresource PATCH**: Controllers must update custom conditions via the Pod `/status` subresource using `PATCH` through a Kubernetes client library (`kubectl patch` does not patch object status directly).
- **Use cases**: Load-balancer target registration (waiting for cloud/LB backend health before marking a Pod ready during rolling updates), cache warm-up gates, or mesh/policy readiness checks.
- **Engineering takeaways for `developing-today/code`**:
  - Treat `Ready` and `ContainersReady` as distinct signals when diagnosing stalled rollouts; inspect `ReadinessGatesNotReady` first whenever containers report `1/1` locally yet receive no Service traffic.
  - Ensure any custom gate controller is idempotent and reconciles on Pod status watch events so Pods are never stranded in `False` after a controller restart.

Refs #21513
Refs #18437
Refs #20785
