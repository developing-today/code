# Track F Supplement (F100-F102): Kubernetes ValidatingAdmissionPolicy & CEL In-Process Admission Control

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Containers, Orchestration & Cloud Infrastructure) -- `F100`, `F101`, `F102`
- **Created**: 2026-12-12T20:42:00Z

## 1. Scope & Motivation

Traditional `ValidatingWebhookConfiguration` admission controllers require
operating an external HTTPS service, managing TLS certificates, and absorbing
network latency and availability risk on every matching API server write.
Kubernetes `ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`)
replaces external validation webhooks for declarative rules by evaluating
Common Expression Language (CEL) expressions directly inside `kube-apiserver`.

## 2. Policy, Binding & Parameter Model (`F100`)

| Resource / Field                       | Role                                                                             | Semantics                                                                                                                                                                                             |
| -------------------------------------- | -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`ValidatingAdmissionPolicy`**        | Defines reusable CEL `validations`, `matchConstraints`, and optional `paramKind` | Evaluated in-process by `kube-apiserver`; each validation returns a boolean (`true` = allowed) and optional `messageExpression` for dynamic failure diagnostics                                       |
| **`ValidatingAdmissionPolicyBinding`** | Binds a policy to target namespaces/resources and sets `validationActions`       | Supports `Deny`, `Warn`, and `Audit` actions (allowing safe shadow rollout via `Audit`/`Warn` before switching to `Deny`)                                                                             |
| **`spec.paramKind` + `paramRef`**      | Parameterizes a single policy across environments via a ConfigMap or CRD         | Exposes matched parameter resources to CEL as the `params` variable; when `paramRef` matches `N` parameter objects, the policy evaluates `N` times with an independent CEL cost budget per evaluation |

## 3. Pre-Filtering, Failure Modes & Safety Guardrails (`F101`)

- **`matchConditions` Pre-Filtering**: Up to 64 CEL `matchConditions` can be
  attached to a policy and evaluated before `validations`. All conditions must
  evaluate to `true` for the policy to apply, enabling fine-grained filtering
  (for example, by request `userInfo`, subresource, or object metadata) without
  inflating webhook traffic.
- **`failurePolicy`**: Defaults to `Fail` (rejecting requests if CEL evaluation
  errors or exceeds its runtime cost budget); can be set to `Ignore` for
  advisory policies.
- **Cluster Lockout Prevention**: `ValidatingAdmissionPolicy` is explicitly
  prevented from matching `ValidatingAdmissionPolicy` or
  `ValidatingAdmissionPolicyBinding` resources themselves, ensuring a buggy
  policy cannot block administrators from deleting or fixing it.
- **Static Type Checking Limits**: The API server runs CEL type checking
  against matched OpenAPI schemas, but type checking does not apply to wildcard
  (`*`) resource rules, caps checked matched types at 10, and does not apply to
  CustomResourceDefinitions (CRDs).

## 4. Operational Trade-Offs vs External Webhooks (`F102`)

- **When to Prefer `ValidatingAdmissionPolicy`**: Purely structural,
  schema-aware, or parameter-driven guardrails (image registry allowlists,
  replica bounds, required labels, securityContext invariants) gain lower
  tail latency, zero extra pods, and native `Audit`/`Warn` staging.
- **When Webhooks Remain Necessary**: Policies requiring external network
  lookups (for example, live image signature verification against an OCI
  registry or external inventory APIs) cannot run inside CEL and still require
  an external webhook.

## 5. Primary References

- Kubernetes Documentation -- Validating Admission Policy:
  https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/
- Kubernetes API Reference -- `ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`):
  https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-v1/
- Kubernetes API Reference -- `ValidatingAdmissionPolicyBinding` (`admissionregistration.k8s.io/v1`):
  https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-admission-policy-binding-v1/
