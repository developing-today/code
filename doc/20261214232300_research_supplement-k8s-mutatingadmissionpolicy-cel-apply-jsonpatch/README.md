# Research Supplement: Kubernetes `MutatingAdmissionPolicy` -- In-Process CEL Admission Mutation

- **Batch**: `21513-b179` (`code-producer-seat`)
- **Track / Cells**: Track F (`F235`-`F237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Mutating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/mutating-admission-policy/), [Explore Validating and Mutating Admission Policies](https://kubernetes.io/docs/tutorials/cluster-management/admission-policies/), and the [`MutatingAdmissionPolicy` API Specification](https://kubespec.dev/kubernetes/admissionregistration.k8s.io/v1beta1/MutatingAdmissionPolicy), covering CEL-based in-process resource mutation without external webhook hops.

## 2. Policy & Binding Architecture (`F235`)

- **Decoupled policy and binding**: A `MutatingAdmissionPolicy` declares CEL mutation logic and optional `spec.paramKind` (for example, a `ConfigMap` parameter resource), while a `MutatingAdmissionPolicyBinding` activates it by referencing `spec.policyName`, scoping target namespaces/resources, and optionally linking `paramRef`. A policy without an active binding does not execute.
- **CEL context variables**: Expressions evaluate directly inside `kube-apiserver` with access to `object` (`null` for `DELETE`), `oldObject` (`null` for `CREATE`), `request`, `params`, `namespaceObject` (`null` for cluster-scoped resources), lazily evaluated `variables`, and `authorizer.requestResource`.

## 3. `ApplyConfiguration` vs `JSONPatch` Mutations (`F236`)

- **Apply Configuration (`ApplyConfiguration`)**: CEL expressions construct typed `Object` / `Object.<fieldName>` values that are merged into the incoming resource via `structured-merge-diff` -- ideal for setting default labels, annotations, or structured pod fields cleanly.
- **JSON Patch (`JSONPatch`)**: CEL expressions return `JSONPatch` operations (`op`, `from`, `path`, `value`) using JSON Pointer paths, with `jsonpatch.escapeKey()` available to escape `~` (`~0`) and `/` (`~1`) in keys (such as annotation or label names containing slashes).

## 4. `failurePolicy`, `reinvocationPolicy` & Safety Exemptions (`F237`)

- **`failurePolicy` (`Fail` default vs `Ignore`)**: Governs CEL parse errors, type-check errors, runtime errors, and invalid `paramKind`/`paramRef` configurations.
- **`reinvocationPolicy` (`Never` vs `IfNeeded`, required)**: Controls whether a binding's mutations may run again if another mutating plugin or webhook modifies the object during the same admission request; Kubernetes provides no ordering guarantee across plugins, webhooks, or bindings.
- **Circular-dependency exemptions**: Admission configuration kinds (including `ValidatingAdmissionPolicies`, `ValidatingAdmissionPolicyBindings`, and `MutatingAdmissionPolicy` itself) are exempt from REST-API-created policies so a faulty policy cannot lock out admission recovery.

## 5. Actionable Engineering Takeaways

1. **Prefer `ApplyConfiguration` over `JSONPatch` for additive defaults**: Leverages `structured-merge-diff` semantics and avoids brittle array-index pointer math; use `jsonpatch.escapeKey()` whenever `JSONPatch` targets keys with `/` or `~`.
2. **Pair `MutatingAdmissionPolicy` defaults with `ValidatingAdmissionPolicy` enforcement**: Makes compliance automatic by default while still rejecting explicit non-compliant overrides.
3. **Keep `IfNeeded` mutations strictly idempotent**: Because reinvocation order across admission plugins and webhooks is unspecified, non-idempotent mutations can duplicate list entries or flap fields.

## 6. References

- [Kubernetes Documentation: Mutating Admission Policy](https://kubernetes.io/docs/reference/access-authn-authz/mutating-admission-policy/)
- [Kubernetes Tutorials: Explore Validating and Mutating Admission Policies](https://kubernetes.io/docs/tutorials/cluster-management/admission-policies/)
- [KubeSpec: `MutatingAdmissionPolicy` Specification](https://kubespec.dev/kubernetes/admissionregistration.k8s.io/v1beta1/MutatingAdmissionPolicy)
