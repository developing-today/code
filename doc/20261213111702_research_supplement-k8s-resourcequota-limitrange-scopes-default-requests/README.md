# Research Supplement: Kubernetes `ResourceQuota` & `LimitRange` -- Scopes & Admission Accounting

- **Batch**: `21513-b107` (`code-producer-seat`)
- **Track / Cells**: Track F (`F139`-`F141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes namespace-level aggregate capacity control (`ResourceQuota`) and per-object constraint/default injection (`LimitRange`) from the [Kubernetes Resource Quotas Documentation](https://kubernetes.io/docs/concepts/policy/resource-quotas/) and [Kubernetes Limit Ranges Documentation](https://kubernetes.io/docs/concepts/policy/limit-range/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Admission-Time Coupling Between `ResourceQuota` and `LimitRange`

- **`ResourceQuota` (Namespace Aggregate)**: Caps total compute resources (`requests.cpu`, `limits.memory`, etc.), storage, and object counts (`pods`, `services`, `configmaps`, `persistentvolumeclaims`) within a namespace. Whenever a `ResourceQuota` tracks a compute resource (such as `requests.cpu` or `limits.memory`), **every new Pod created in that namespace MUST specify that resource** on all containers or be rejected at admission.
- **`LimitRange` (Per-Object Defaults & Bounds)**: Constrains individual Pods, Containers, or PersistentVolumeClaims with `min`, `max`, `maxLimitRequestRatio`, `default` (limit), and `defaultRequest`. During admission, the `LimitRange` mutating admission controller **injects `default` / `defaultRequest` first**, after which validation enforces min/max/ratio bounds and `ResourceQuota` evaluates aggregate headroom.
- **Admission-Only Enforcement**: Neither `ResourceQuota` nor `LimitRange` retroactively evicts or mutates already-running Pods; existing Pods continue running while new Pod creations are blocked until usage drops below the hard cap.

### 2.2 `PriorityClass` Scoping via `scopeSelector`

A `ResourceQuota` can restrict its scope to Pods matching a specific `PriorityClass` using `spec.scopeSelector`, allowing operators to reserve high-priority capacity separately from best-effort or low-priority workloads. When scoped to `PriorityClass`, the quota tracks Pod-scoped compute/count resources (such as `pods`, CPU, and memory) matching that selector.

### 2.3 Silent Controller Failure Mode (`FailedCreate`)

When a Deployment or StatefulSet scales up in a quota-exhausted namespace (or lacks container requests without a `LimitRange`), the Deployment spec update itself succeeds, while the underlying ReplicaSet fails to create Pods. Operators must inspect ReplicaSet events (`kubectl get events -n <ns> --field-selector reason=FailedCreate`) to surface `forbidden: exceeded quota` or `must specify limits.cpu/requests.cpu` errors.

## 3. Architecture & Operational Guardrails

| Hazard                                                               | Root Cause                                                                          | Guardrail                                                                                                       |
| -------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Every Pod without explicit requests is rejected after adding a quota | Compute `ResourceQuota` requires every container to declare tracked requests/limits | Always pair every compute `ResourceQuota` with a namespace `LimitRange` defining `default` and `defaultRequest` |
| Deployment rollout hangs with zero error on `kubectl apply`          | Quota rejection occurs asynchronously at ReplicaSet Pod creation (`FailedCreate`)   | Alert on ReplicaSet `FailedCreate` events and namespace quota utilization >= 80%                                |
| Low-priority batch jobs starve high-priority services                | Single unscoped namespace quota shared across priority tiers                        | Partition capacity with `ResourceQuota` `scopeSelector` matching `PriorityClass`                                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Resource Quotas -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/policy/resource-quotas/)
- [Limit Ranges -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/policy/limit-range/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Deployment rollout hangs with zero error on `kubectl apply` | Quota rejection occurs asynchronously at ReplicaSet Pod creation (`FailedCreate`) | Alert on ReplicaSet `FailedCreate` events and namespace quota utilization >= 80% |
  | Low-priority batch jobs starve high-priority services | Single unscoped namespace quota shared across priority tiers | Partition capacity with `ResourceQuota` `scopeSelector` matching `PriorityClass` |
