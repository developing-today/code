# Research Supplement: Kubernetes `ValidatingAdmissionPolicy` -- In-Process CEL, Bindings & `failurePolicy`

- **Batch**: `21513-b123` (`code-producer-seat`)
- **Track / Cells**: Track F (`F160`-`F162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes declarative in-process admission validation using the Common Expression Language (`CEL`) from [Kubernetes Validating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/), [ValidatingAdmissionPolicy v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-v1/), and [ValidatingAdmissionPolicyBinding v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-binding-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Policy + Binding Separation & `validationActions`

- **In-Process Evaluation**: `ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`) evaluates CEL expressions directly inside `kube-apiserver` without external webhook network hops, reducing admission latency and eliminating webhook-availability blast radius. Each `(policy, binding, param)` evaluation receives an independent CEL cost budget.
- **Binding & Enforcement Modes**: A policy does nothing until linked by a `ValidatingAdmissionPolicyBinding`, which scopes matched resources/namespaces and sets one or more `validationActions` (a deduplicated set):
  - `Deny`: rejects the API request on validation failure.
  - `Warn`: returns a warning header to the requesting client while allowing the request.
  - `Audit`: records the validation failure in the API server audit event.
- **Self-Lockout Guardrail**: To prevent unrecoverable cluster lockouts, `ValidatingAdmissionPolicy` `matchConstraints` cannot match `ValidatingAdmissionPolicy` or `ValidatingAdmissionPolicyBinding` objects themselves.

### 2.2 `matchConditions`, Parameterization & `failurePolicy`

- **Match Conditions Logic**: Up to 64 CEL `matchConditions` gate policy execution:
  1. If **any** `matchCondition` evaluates to `false`, the policy is skipped regardless of other errors.
  2. If **all** `matchConditions` evaluate to `true`, the policy validations run.
  3. If any `matchCondition` errors (with none `false`), `failurePolicy: Fail` (the default) rejects the request while `failurePolicy: Ignore` skips the policy.
- **Failure Policy Scope**: `failurePolicy` governs CEL parse errors, type-check errors, runtime errors, and misconfigured `paramKind`/`paramRef` definitions -- it does **not** override validations that cleanly evaluate to `false` (which follow `validationActions`). When `failurePolicy: Fail` is active, runtime/config failures are enforced according to the binding's `validationActions`.
- **Parameterized Policies**: Policies declare `spec.paramKind` (e.g., a `ConfigMap` or CRD), and bindings select parameter instances via `paramRef` with required `parameterNotFoundAction` (`Allow` treats missing parameters as passing; `Deny` applies `failurePolicy`).

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                                 | Guardrail                                                                                                          |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| Cluster-wide admission outage on policy typo or missing CRD param | Deploying new policies directly with `validationActions: [Deny]` and `failurePolicy: Fail` | Roll out new bindings with `[Warn, Audit]` first and inspect `status.typeChecking` warnings before enabling `Deny` |
| Unbounded expression latency in `kube-apiserver`                  | Writing expensive nested comprehensions across large object lists                          | Rely on Kubernetes static CEL cost-budget checks and narrow `matchConstraints` / `matchConditions` early           |
| Silent bypass when parameter CRs are accidentally deleted         | Setting `parameterNotFoundAction: Allow` on security-critical policies                     | Use `parameterNotFoundAction: Deny` with `failurePolicy: Fail` for mandatory guardrails                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Validating Admission Policy -- Kubernetes Documentation](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/)
- [ValidatingAdmissionPolicy v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-v1/)
- [ValidatingAdmissionPolicyBinding v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-binding-v1/)
