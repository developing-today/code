# Research Supplement: Kubernetes `MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`)

- **Batch**: `21513-b220` (`offset-producer-seat`)
- **Track / Tasks**: Track F (`F289`, `F290`, `F291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes API Reference, `MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`): https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-webhook-configuration-v1/
  - Kubernetes Concepts, _Dynamic Admission Control_: https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/

## 1. Request Matching: `rules`, `matchPolicy`, and Selectors (F289)

`MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`) registers admission webhooks that may accept, reject, or mutate incoming API objects. Each webhook entry filters requests through three layered stages before invoking the remote endpoint:

- **`rules`**: Matches combinations of `operations` (`CREATE`, `UPDATE`, `DELETE`, `CONNECT`, `*`), `apiGroups` (`""` for core), `apiVersions`, `resources` (`*` matches resources only; `*/*` matches resources and subresources; `pods/*` or `*/status` targets subresources), and `scope` (`Cluster`, `Namespaced`, `*`).
- **`matchPolicy`**: Defaults to `Equivalent` (intercepts requests modifying a listed resource even via another API group/version, converting the object to a version declared in `rules`), vs. `Exact` (matches only the exact group/version/resource in `rules`).
- **`namespaceSelector` & `objectSelector`**: Both default to empty `LabelSelector` (matching everything). For a `Namespace` object itself, `namespaceSelector` evaluates `object.metadata.labels`, whereas other cluster-scoped objects are never skipped by `namespaceSelector`. `objectSelector` evaluates both `oldObject` and `newObject` and matches if either satisfies the selector.

## 2. CEL `matchConditions` and Error Precedence (F290)

Stable since Kubernetes 1.30, `matchConditions` supports up to **64** CEL expressions per webhook to fine-tune filtering after `rules`, `namespaceSelector`, and `objectSelector` match. CEL expressions have access to `object` (`null` on `DELETE`), `oldObject` (`null` on `CREATE`), `request`, `authorizer`, and `authorizer.requestResource`.

Evaluation precedence is strictly ordered:

1. If **any** `matchCondition` evaluates to `FALSE`, the webhook is skipped.
2. If **all** `matchConditions` evaluate to `TRUE`, the webhook is called.
3. If any `matchCondition` evaluates to an error (and none evaluated to `FALSE`):
   - `failurePolicy: Fail` rejects the API request.
   - `failurePolicy: Ignore` ignores the error and skips the webhook.

## 3. `reinvocationPolicy` and Idempotent Mutation (F291)

Because multiple mutating admission plugins and webhooks can run in sequence during a single admission evaluation, `reinvocationPolicy` controls whether a webhook observes subsequent mutations:

| `reinvocationPolicy` | Behavior                                                                                                                                     |
| :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- |
| `Never` (default)    | The webhook is called at most once per admission evaluation.                                                                                 |
| `IfNeeded`           | The webhook may be called again during the same admission evaluation if another admission plugin modifies the object after the initial call. |

Webhooks opting into `reinvocationPolicy: IfNeeded` must be strictly idempotent (avoiding duplicate sidecar containers, duplicate env vars, or oscillating patches across re-invocations).

## 4. Implementation Checklist for Spec-Gen Tooling

- Keep `matchPolicy: Equivalent` unless a webhook specifically depends on an exact API group/version wire form.
- Bound `matchConditions` to at most 64 expressions and handle `null` `object` (`DELETE`) and `oldObject` (`CREATE`) safely in CEL predicates.
- Require idempotency tests whenever `reinvocationPolicy: IfNeeded` is enabled in generated webhook specs.
