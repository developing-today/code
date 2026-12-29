# Research Supplement: Kubernetes `MutatingAdmissionPolicy` -- CEL `ApplyConfiguration`, `JSONPatch` & `reinvocationPolicy`

- **Batch**: `21513-b100` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F130`-`F132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes in-process CEL admission mutation from [Kubernetes Mutating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/mutating-admission-policy/), [MutatingAdmissionPolicy API (`admissionregistration.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-admission-policy-v1/), and the [Kubernetes API Reference](https://kubernetes.io/docs/reference/generated/kubernetes-api/v1.37/). `MutatingAdmissionPolicy` replaces many external mutating admission webhooks with low-latency, in-API-server CEL expressions.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Two Mutation Patch Types (`ApplyConfiguration` vs `JSONPatch`)

Every `MutatingAdmissionPolicy` declares a non-empty ordered `mutations` array where each entry selects one of two patch strategies:

- **`ApplyConfiguration`**: Constructs a typed partial object (`Object`, `Object.spec`, `Object.spec.containers`, etc.) that the API server merges into the incoming resource using **Server-Side Apply (SSA) merge semantics** (ideal for idempotently injecting labels, sidecars, or defaults).
- **`JSONPatch`**: Emits RFC 6902 `JSONPatch` operations (`op`, `from`, `path`, `value`) via CEL, using `jsonpatch.escapeKey()` to escape JSON pointer keys containing `/` or `~`.

### 2.2 Bindings, Parameters & `reinvocationPolicy`

- **Activation via Binding**: A `MutatingAdmissionPolicy` is inactive until a matching `MutatingAdmissionPolicyBinding` references `spec.policyName` and scopes it to target resources/namespaces (optionally linking a parameter object such as a `ConfigMap` via `spec.paramKind` / `spec.paramRef`; if `paramKind` is set but `paramRef` is omitted, `params` evaluates to `null`).
- **`reinvocationPolicy` (`Never` vs `IfNeeded`)**: Controls whether a binding's mutations may be re-evaluated if a later mutating admission plugin modifies the object within the same admission request (`Never` runs at most once per binding; `IfNeeded` re-runs on subsequent modifications).
- **Circular-Dependency Exemptions**: To prevent self-bricking the admission chain, REST-API-created policies cannot mutate `ValidatingAdmissionPolicies`, `ValidatingAdmissionPolicyBindings`, `MutatingAdmissionPolicies`, or `MutatingAdmissionPolicyBindings`.

## 3. Architecture & Operational Guardrails

| Hazard                                                       | Root Cause                                                                                 | Guardrail                                                                                                                |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| Invalid JSON Pointer paths on annotation/label keys          | Keys containing `/` or `~` interpolated directly into `JSONPatch` `path`                   | Always wrap dynamic keys with `jsonpatch.escapeKey()` or prefer `ApplyConfiguration` (SSA merge)                         |
| Policy silently does nothing after creation                  | `MutatingAdmissionPolicy` created without a corresponding `MutatingAdmissionPolicyBinding` | Always deploy policy + binding pairs together and verify `matchConditions` against test objects                          |
| Non-idempotent mutations looping or duplicating list entries | Using `reinvocationPolicy: IfNeeded` with append-only `JSONPatch` operations               | Guard `matchConditions` to check whether the target field/sidecar already exists, or use idempotent `ApplyConfiguration` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Mutating Admission Policy -- Kubernetes Documentation](https://kubernetes.io/docs/reference/access-authn-authz/mutating-admission-policy/)
- [MutatingAdmissionPolicy (`admissionregistration.k8s.io/v1`) -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-admission-policy-v1/)
- [Kubernetes API Reference (`reinvocationPolicy` / `mutations`)](https://kubernetes.io/docs/reference/generated/kubernetes-api/v1.37/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Invalid JSON Pointer paths on annotation/label keys | Keys containing `/` or `~` interpolated directly into `JSONPatch` `path` | Always wrap dynamic keys with `jsonpatch.escapeKey()` or prefer `ApplyConfiguration` (SSA merge) |
  | Policy silently does nothing after creation | `MutatingAdmissionPolicy` created without a corresponding `MutatingAdmissionPolicyBinding` | Always deploy policy + binding pairs together and verify `matchConditions` against test objects |
  | Non-idempotent mutations looping or duplicating list entries | Using `reinvocationPolicy: IfNeeded` with append-only `JSONPatch` operations | Guard `matchConditions` to check whether the target field/sidecar already exists, or use idempotent `ApplyConfiguration` |
