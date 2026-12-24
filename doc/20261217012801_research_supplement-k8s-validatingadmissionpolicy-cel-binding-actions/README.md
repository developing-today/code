# Research Supplement: Kubernetes `ValidatingAdmissionPolicy` (CEL Admission Control)

- **Batch**: `21513-b276`
- **Track / Cells**: Track F (`F364`-`F366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Architecture and Stability

`ValidatingAdmissionPolicy` (stable/GA since **Kubernetes v1.30**) provides declarative, in-process admission validation evaluated directly inside `kube-apiserver` using the **Common Expression Language (CEL)** -- eliminating the operational latency, certificate lifecycle, and network failure modes of external validating webhooks for common policy checks.

A complete enforcement configuration pairs two resources:

1. **`ValidatingAdmissionPolicy`**: Declares `spec.matchConstraints`, optional `spec.paramKind` (referencing a ConfigMap or CRD schema for parameterization), `spec.failurePolicy` (`Fail` or `Ignore`), and `spec.validations` (CEL expressions plus optional `messageExpression`).
2. **`ValidatingAdmissionPolicyBinding`**: Links a policy to target namespaces/resources and declares one or more `validationActions` (`Deny`, `Warn`, `Audit`) plus optional `paramRef`. A policy has no effect until at least one binding activates it.

## 2. CEL Variables, Actions, and Failure Semantics

| Feature               | Supported Values / Behavior                                                                                                                                            |
| --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| CEL Context Variables | `object`, `oldObject`, `request`, `params`, and `namespaceObject` (available in both `validations` and `messageExpression`).                                           |
| `validationActions`   | `Deny` (rejects API request), `Warn` (returns warning header to client), `Audit` (records violation in API audit event). Multiple actions may be combined per binding. |
| `failurePolicy`       | `Fail` (evaluation errors reject the request) vs `Ignore` (evaluation errors allow the request to proceed).                                                            |
| Parameterization      | One `ValidatingAdmissionPolicy` can be bound multiple times with different `paramRef` resources (for example, `maxReplicas: 3` in dev vs `maxReplicas: 100` in prod).  |

## 3. Security and Control-Plane Guardrails

- **Authorization for Parameters**: Policy authors/binders must hold read access to resources referenced by `paramKind` / `paramRef`.
- **Self-Protection**: `kube-apiserver` restricts policies from blocking modifications to `ValidatingAdmissionPolicyBinding` objects themselves so broken policies cannot permanently lock out cluster recovery.
- **Namespace Label Trust**: Because users with admin access to a namespace can edit custom labels on that namespace (unlike the protected `kubernetes.io/metadata.name` label), bindings relying on namespace selectors must restrict write permissions on those labels.
- **Pairing with Mutation**: `ValidatingAdmissionPolicy` can be paired with `MutatingAdmissionPolicy` (for setting compliant defaults) while keeping validation as the final enforcement gate.

## 4. Primary Sources

- [Kubernetes Documentation: Validating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/validating-admission-policy/)
- [Kubernetes Tutorials: Explore Validating and Mutating Admission Policies](https://kubernetes.io/docs/tutorials/cluster-management/admission-policies/)
