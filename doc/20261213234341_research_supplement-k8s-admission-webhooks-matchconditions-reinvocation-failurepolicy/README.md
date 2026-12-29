# Research Supplement: Kubernetes -- Admission Webhooks (`matchConditions`, `reinvocationPolicy` & `failurePolicy`)

- **Batch**: `21513-b132` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F172`-`F174`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes dynamic admission webhook matching, CEL `matchConditions`, `reinvocationPolicy`, and `failurePolicy` semantics from [Kubernetes Documentation: Dynamic Admission Control](https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/) and [Kubernetes API Reference: `MutatingWebhookConfiguration` v1](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-webhook-configuration-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `matchPolicy`, `objectSelector` & CEL `matchConditions`

- **`Exact` vs `Equivalent` Matching**: `matchPolicy` defaults to `Equivalent`, ensuring requests modifying a target resource through another API group/version are converted to the webhook's registered version and still intercepted (preventing version-downgrade bypasses that occur under `Exact`).
- **CEL `matchConditions` (Stable Since v1.30)**: Up to **64** CEL expressions can filter requests already matched by `rules`, `namespaceSelector`, and `objectSelector`, with access to `object` (`null` on `DELETE`), `oldObject` (`null` on `CREATE`), `request`, `authorizer`, and `authorizer.requestResource`. Exact evaluation precedence is: (1) if **any** condition evaluates to `false`, skip the webhook (even if another errors); (2) if **all** evaluate to `true`, call the webhook; (3) if any errors and none are `false`, reject when `failurePolicy: Fail` or skip when `failurePolicy: Ignore`.
- **Opt-In Risk of `objectSelector`**: Because `objectSelector` matches if either `oldObject` or `newObject` has the label, Kubernetes explicitly warns to use `objectSelector` only for **opt-in** webhooks -- end users can otherwise bypass security webhooks by omitting/changing labels.

### 2.2 `reinvocationPolicy` & Mutating-vs-Validating Ordering

- **`Never` vs `IfNeeded`**: `reinvocationPolicy` defaults to `Never` (called at most once per admission). Setting `IfNeeded` lets the API server invoke a mutating webhook again if a later admission plugin modifies the object, and the API server may reorder `IfNeeded` webhooks to reduce extra calls.
- **Validating After Final Mutation**: Validating admission webhooks always run **after** all mutating plugins and schema validation complete; policies that must inspect final state (or have side effects) belong in a `ValidatingWebhookConfiguration` rather than a mutating webhook.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                    | Guardrail                                                                                                                                              |
| ----------------------------------------------------------- | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Security webhook bypass via label manipulation              | Relying on `objectSelector` to enforce mandatory security policies                            | Enforce mandatory policies via `namespaceSelector` + CEL `matchConditions` + `matchPolicy: Equivalent`, reserving `objectSelector` for opt-in features |
| Cluster deadlock when webhook pods cannot start             | `failurePolicy: Fail` matching `kube-system` or the webhook's own namespace                   | Exclude `kube-system` and the webhook's own namespace in `namespaceSelector` (or `matchConditions`) and set short `timeoutSeconds`                     |
| Unvalidated mutations introduced by later mutating webhooks | Enforcing invariants inside a `MutatingWebhookConfiguration` with `reinvocationPolicy: Never` | Separate mutation from enforcement: use a `ValidatingWebhookConfiguration` (or `ValidatingAdmissionPolicy`) to check final post-mutation state         |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Dynamic Admission Control -- Kubernetes Documentation](https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/)
- [`MutatingWebhookConfiguration` v1 -- Kubernetes API Reference](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-webhook-configuration-v1/)
