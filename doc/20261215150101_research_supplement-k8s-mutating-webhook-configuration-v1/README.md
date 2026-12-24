# Kubernetes `MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`): Reinvocation, Failure Policy, and Side-Effect Contracts

- **Batch**: `21513-b211` (Track F, items `F277`-`F279`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Kubernetes API Reference -- `MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`)](https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/mutating-webhook-configuration-v1/)
  - [Kubernetes Documentation -- Dynamic Admission Control](https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/)

## 1. Request Matching, `matchPolicy`, and `matchConditions` (`F277`)

`MutatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`) registers external HTTP admission webhooks that can accept, reject, or patch incoming API objects before persistence.

- **`matchPolicy`**:
  - `Exact`: Invokes the webhook only when the request API group/version/resource matches a rule verbatim.
  - `Equivalent`: Matches equivalent API versions of the same resource and converts objects to the version declared in the webhook rule before sending the `AdmissionReview`.
- **`matchConditions` (CEL)**: Fine-grained guards evaluated before calling the webhook. If any condition evaluates to `false` (even if another errors), the API server skips the webhook. If any condition errors and none evaluates to `false`, the request is rejected when `failurePolicy: Fail` or the webhook is skipped when `failurePolicy: Ignore`.
- **Naming reservation**: Configuration names must be valid DNS subdomain names, and names ending in `.static.k8s.io` are reserved for manifest-based admission control.

## 2. `reinvocationPolicy` and Idempotency (`F278`)

Because mutating admission plugins run sequentially and a later plugin can modify an object after an earlier webhook returned, `reinvocationPolicy` controls whether a webhook may be called again during the same admission pass:

- `Never` (default): The webhook is called at most once per admission evaluation.
- `IfNeeded`: The API server may re-invoke the webhook if subsequent admission plugins mutate the object. Webhooks opting into `IfNeeded` must be idempotent and avoid non-convergent mutation loops with other webhooks.

## 3. `failurePolicy`, `sideEffects`, and Timeouts (`F279`)

| Field                     | Allowed Values (`v1`)     | Default & Operational Effect                                                                                                   |
| ------------------------- | ------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `failurePolicy`           | `Fail`, `Ignore`          | Defaults to `Fail`; unrecognized errors or timeouts reject the API request under `Fail` and allow continuation under `Ignore`. |
| `sideEffects`             | `None`, `NoneOnDryRun`    | Required in `v1`; `NoneOnDryRun` requires the webhook to suppress side effects whenever `dryRun: true` is set on the request.  |
| `timeoutSeconds`          | `1`..`30`                 | Defaults to `10` seconds; keep short on critical paths to avoid stalling control-plane writes.                                 |
| `admissionReviewVersions` | e.g., `["v1", "v1beta1"]` | Must include at least one version known to the API server; otherwise calls fail under `failurePolicy`.                         |

## 4. Operational Audit Checklist

- Exclude `kube-system` or control-plane namespaces via `namespaceSelector` when setting `failurePolicy: Fail` so a broken webhook cannot deadlock cluster recovery.
- Verify any webhook using `reinvocationPolicy: IfNeeded` is idempotent on already-patched objects.
