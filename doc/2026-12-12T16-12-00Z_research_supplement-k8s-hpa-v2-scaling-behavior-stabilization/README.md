# Track F Supplement (F88-F90): Kubernetes HorizontalPodAutoscaler (v2) Scaling Behavior & Stabilization

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Cloud Infrastructure, Containers & Orchestration) -- `F88`, `F89`, `F90`
- **Created**: 2026-12-12T16:12:00Z

## 1. Scope & Motivation

A Kubernetes `HorizontalPodAutoscaler` (`autoscaling/v2`) periodically computes
desired replica counts from CPU/memory utilization or custom/external metrics.
Without explicit `spec.behavior` tuning, noisy metrics or brief traffic dips
cause rapid scale-up/scale-down oscillation ("thrashing"), wasting cold-start
CPU, dropping in-flight connections, and destabilizing downstream caches.
Configuring asymmetric `scaleUp` and `scaleDown` policies with
`stabilizationWindowSeconds` separates fast burst response from conservative
capacity release.

## 2. `spec.behavior` Primitives: `scaleUp` vs. `scaleDown` (`F88`)

| Setting                                    | Default Behavior (`autoscaling/v2`)                                                    | Tuning Guidance                                                                                                         |
| ------------------------------------------ | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| **`scaleUp.stabilizationWindowSeconds`**   | `0` seconds (react immediately to bursts)                                              | Keep `0` (or small `15-30s`) for latency-sensitive APIs so traffic spikes scale out immediately                         |
| **`scaleDown.stabilizationWindowSeconds`** | `300` seconds (5 minutes; picks the **highest** recommendation observed in the window) | Raise to `300-600s` for services with warm JIT/cache state or bursty traffic waves                                      |
| **`policies` (`Percent` & `Pods`)**        | Default `scaleUp`: `max(100% / 15s, 4 Pods / 15s)`; default `scaleDown`: `100% / 15s`  | Combine a `Percent` policy and a `Pods` floor/cap over `periodSeconds` to bound step size                               |
| **`selectPolicy`**                         | `Max` (default: pick the policy allowing the largest change)                           | Use `Min` on `scaleDown` to enforce the most conservative rate limit, or `Disabled` to temporarily freeze one direction |

## 3. Preventing Thrashing & Metric Distortion (`F89`)

- **Require CPU/Memory `requests` on Every Container**: Utilization-based HPA
  computes `current_usage / resource_request`. If any container in the Pod
  omits `resources.requests.cpu`, the HPA cannot compute utilization and fails
  to scale.
- **Avoid Scaling Directly on Unbounded Memory Alone**: Garbage-collected
  runtimes (JVM, Go, Node.js) hold heap memory after traffic drops; scaling on
  memory utilization without a conservative `scaleDown` stabilization window or
  request-rate/latency metric can pin replicas at `maxReplicas` or thrash on GC
  cycles.
- **Account for Startup Warm-Up**: Pair HPA with `startupProbe` /
  `readinessProbe` so unready Pods spinning up with CPU spikes do not distort
  average utilization before serving traffic.

## 4. Production HPA Checklist (`F90`)

- **Asymmetric Scaling Profile**: Fast `scaleUp` (`stabilizationWindowSeconds: 0`,
  `selectPolicy: Max`) paired with gradual `scaleDown`
  (`stabilizationWindowSeconds: 300`, `selectPolicy: Min`, e.g., at most `10%`
  per `60s`).
- **Never Combine HPA + VPA on the Same Resource Metric**: Running Vertical Pod
  Autoscaler (in `Auto`/`Recreate` mode) and HPA both targeting CPU/memory
  creates competing control loops; if both are used, drive HPA on custom
  request/queue metrics.
- **Set `minReplicas >= 2` for Production**: Pair with `PodDisruptionBudget`
  and topology spread constraints so voluntary drains never drop availability.

## 5. Primary References

- Kubernetes Official Documentation -- Horizontal Pod Autoscaling (`spec.behavior`, `stabilizationWindowSeconds`, `policies`):
  https://v1-32.docs.kubernetes.io/docs/tasks/run-application/horizontal-pod-autoscale/
  | Setting | Default Behavior (`autoscaling/v2`) | Tuning Guidance |
  | --- | --- | --- |
  | **`scaleUp.stabilizationWindowSeconds`** | `0` seconds (react immediately to bursts) | Keep `0` (or small `15-30s`) for latency-sensitive APIs so traffic spikes scale out immediately |
  | **`scaleDown.stabilizationWindowSeconds`** | `300` seconds (5 minutes; picks the **highest** recommendation observed in the window) | Raise to `300-600s` for services with warm JIT/cache state or bursty traffic waves |
  | **`policies` (`Percent` & `Pods`)** | Default `scaleUp`: `max(100% / 15s, 4 Pods / 15s)`; default `scaleDown`: `100% / 15s` | Combine a `Percent` policy and a `Pods` floor/cap over `periodSeconds` to bound step size |
  | **`selectPolicy`** | `Max` (default: pick the policy allowing the largest change) | Use `Min` on `scaleDown` to enforce the most conservative rate limit, or `Disabled` to temporarily freeze one direction |
