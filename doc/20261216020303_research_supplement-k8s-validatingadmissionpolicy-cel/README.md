# Research Supplement: Kubernetes `ValidatingAdmissionPolicy` (CEL)

- **Batch**: `21513-b233` | **Track**: `F` (`F307`-`F309`)
- **Primary Source**: [Kubernetes Docs: Validating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. F307 -- Declarative In-Process Admission Control with CEL

`ValidatingAdmissionPolicy` (`admissionregistration.k8s.io/v1`) embeds the Common Expression Language (CEL) directly inside `kube-apiserver`, replacing external validating admission webhooks for pure validation rules and removing webhook network latency, TLS certificate rotation, and availability failure modes.

- **Policy + Binding Decoupling**:
  - `ValidatingAdmissionPolicy` defines reusable validation rules (`spec.validations` CEL expressions), optional `spec.paramKind` (referencing a `ConfigMap` or CRD schema for policy parameters), `spec.matchConstraints`, and `spec.failurePolicy` (`Fail` or `Ignore`).
  - `ValidatingAdmissionPolicyBinding` attaches a policy to specific cluster/namespace scopes (`spec.matchResources`), supplies a concrete `spec.paramRef` when parameterized, and declares enforcement via `spec.validationActions`.
- **Multiple Bindings per Policy**: One `ValidatingAdmissionPolicy` (for example, capping Deployment replicas via `params.maxReplicas`) can be bound simultaneously to staging (`maxReplicas: 3`) and production (`maxReplicas: 100`) namespaces through separate bindings.

## 2. F308 -- Enforcement Actions, CEL Variables, and Error Semantics

- **`validationActions`**: Every `ValidatingAdmissionPolicyBinding` MUST specify one or more actions:
  - `Deny`: Rejects the API request on validation failure.
  - `Warn`: Allows the request while returning an HTTP `Warning` header to the client.
  - `Audit`: Records the validation failure in the API server audit event.
- **CEL Evaluation Context**: Both `spec.validations[i].expression` and `spec.validations[i].messageExpression` have access to `object`, `oldObject`, `request`, `params`, and `namespaceObject`. Even for schemaless Custom Resources, CEL guarantees access to `apiVersion`, `kind`, `metadata.name`, and `metadata.generateName`, and supports Boolean short-circuiting.
- **`failurePolicy` (`Fail` vs. `Ignore`)**: Controls behavior when evaluating the policy errors (e.g., runtime expression error or missing required parameter resource). `Fail` rejects the admission request closed, whereas `Ignore` allows the request to proceed.
- **Parameter RBAC Check**: Users creating or updating bindings/policies are expected to hold read permissions on the resources referenced by `paramKind` and `paramRef`.

## 3. F309 -- Operational Rollout and Spec-Gen Invariants

- **Progressive Policy Rollout**: Operators can safely roll out new constraints by binding initially with `validationActions: [Warn, Audit]` to observe violations in audit logs without breaking workloads, then promoting to `[Deny, Audit]` once existing manifests comply.
- **Friendly Diagnostics (`messageExpression`)**: Using CEL `messageExpression` produces dynamic, object-aware rejection messages (naming the offending field and limit) instead of static strings.
- **Spec-Gen Invariants**: Any Kubernetes admission-policy generator or manifest validator MUST enforce: (1) every `ValidatingAdmissionPolicy` has at least one `ValidatingAdmissionPolicyBinding` with non-empty `validationActions`, (2) `params.*` references in CEL expressions only appear when `spec.paramKind` is set (and guarded when parameters are optional), (3) explicit `failurePolicy: Fail` for security-critical invariants, and (4) scoped `matchResources` preventing unintended lockouts on `kube-system`.
