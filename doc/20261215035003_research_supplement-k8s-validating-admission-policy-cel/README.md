# Research Supplement: Kubernetes `ValidatingAdmissionPolicy` & `ValidatingAdmissionPolicyBinding` (`admissionregistration.k8s.io/v1`)

- **Batch**: `21513-b188` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F247`-`F249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the official Kubernetes documentation for [Validating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/), the [`ValidatingAdmissionPolicy` v1 API reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-v1/), and the [`ValidatingAdmissionPolicyBinding` v1 API reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-binding-v1/), detailing declarative in-process CEL admission control.

## 2. Policy & Binding Architecture (`F247`)

- **In-process CEL validation**: `ValidatingAdmissionPolicy` evaluates Common Expression Language (CEL) expressions directly inside `kube-apiserver`, eliminating webhook network hops, TLS rotation, and external availability dependencies for pure validation rules.
- **Separation of policy and scope via bindings**: `ValidatingAdmissionPolicyBinding` links a required `policyName` to a namespace/object scope, optional parameter resources (`paramRef`), and a deduplicated `validationActions` set (`Deny`, `Warn`, `Audit`). If `policyName` refers to a missing policy, the binding is invalid and ignored.
- **Parameterized rules (`paramKind`)**: Policies can declare `paramKind` (pointing to a `ConfigMap` or CRD) and reference fields via `params.*` in CEL. Optional parameter fields should use short-circuit OR guards (`!has(params.optionalNumber) || ...`) to avoid evaluation errors when omitted.

## 3. `matchConditions` Evaluation Order & `failurePolicy` (`F248`)

- **Up to 64 `matchConditions`**: Fine-grained CEL preconditions filter admission requests before main validations run. Evaluation follows strict three-outcome semantics:
  1. If **any** `matchCondition` evaluates to `false`, the policy is skipped (even if another condition errored).
  2. If **all** `matchConditions` evaluate to `true`, the policy's validations execute.
  3. If at least one condition errors and **none** evaluate to `false`, `failurePolicy` governs the outcome (`Fail`, the default, rejects the request; `Ignore` skips the policy).
- **Messages & audit annotations**: If a dynamic `messageExpression` errors or returns a multi-line string, the API server falls back to the static `message` field. Each `auditAnnotations` `valueExpression` is capped at 5 KB.

## 4. Built-In Self-Protection & Rollout Safety (`F249`)

- **Preventing cluster lockout**: Kubernetes enforces self-protection so `ValidatingAdmissionPolicy` rules cannot match `ValidatingAdmissionPolicy` or `ValidatingAdmissionPolicyBinding` resources themselves, preventing a buggy policy from blocking operators from fixing or deleting it.
- **Progressive enforcement**: Teams can bind a new policy with `validationActions: ["Audit", "Warn"]` first to observe violations in audit logs and client warnings before switching to `Deny`.

## 5. Actionable Engineering Takeaways

1. **Prefer `ValidatingAdmissionPolicy` over validating webhooks for stateless checks**: Removes webhook latency and availability failure modes from the API server critical path.
2. **Always provide a static `message` fallback alongside `messageExpression` and guard optional `params.*` with `has()`**: Prevents unexpected `failurePolicy: Fail` rejections caused by CEL runtime evaluation errors.
3. **Roll out with `Audit` + `Warn` bindings before enabling `Deny`**: Validates CEL expressions and `matchConditions` against live cluster traffic safely.

## 6. References

- [Kubernetes Documentation: Validating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/)
- [Kubernetes API Reference: `ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-v1/)
- [Kubernetes API Reference: `ValidatingAdmissionPolicyBinding` (`admissionregistration.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-binding-v1/)
