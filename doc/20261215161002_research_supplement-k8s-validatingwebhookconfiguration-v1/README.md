# Kubernetes `ValidatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`)

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b213` / Track F (`F280`-`F282`)
- **Primary References**:
  - Kubernetes API Reference: `ValidatingWebhookConfiguration` (`https://kubernetes.io/docs/reference/kubernetes-api/admissionregistration/validating-webhook-configuration-v1/`).
  - Kubernetes Documentation: _Dynamic Admission Control_ (`https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/`).
  - Kubernetes Documentation: _Admission Webhook Good Practices_ (`https://kubernetes.io/docs/concepts/cluster-administration/admission-webhooks-good-practices/`).

## 1. Role in the Admission Pipeline

`ValidatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`) registers HTTP callbacks invoked by the `ValidatingAdmissionWebhook` admission controller to accept or reject Kubernetes API objects **without mutating them**. Unlike mutating webhooks, validating webhooks run **after** all mutating admission plugins and mutating webhooks have completed, guaranteeing they inspect the final object state prior to etcd persistence.

## 2. Key `ValidatingWebhook` Configuration Fields

1. **`admissionReviewVersions` (required)**: Ordered list of `AdmissionReview` versions (e.g., `["v1", "v1beta1"]`) accepted by the webhook. The API server picks the first supported version; if none match, calls fail and follow `failurePolicy`.
2. **`clientConfig` (required)**: Defines endpoint URL or in-cluster `Service` reference plus CA bundle for TLS verification.
3. **`failurePolicy` (default `Fail`)**: Governs unrecognized webhook errors and timeouts:
   - `Fail`: Rejects the API request (metrics reason `calling_webhook_error`).
   - `Ignore`: Allows the API request to proceed when the webhook errors or times out.
4. **`matchPolicy` (`Exact` | `Equivalent`)**:
   - `Exact`: Intercepts requests only when API group/version/resource match `rules` verbatim.
   - `Equivalent`: Intercepts requests modifying the same underlying resource through other API groups or versions, converting objects to the version declared in `rules`.
5. **`matchConditions` (max 64 CEL expressions)**: Pre-filters requests before calling the webhook:
   - If **any** condition evaluates to `false`, the webhook is skipped (even if another condition errored).
   - If **all** conditions evaluate to `true`, the webhook is called.
   - If any condition errors (and none is `false`), `failurePolicy: Fail` rejects the request without calling the webhook, while `failurePolicy: Ignore` skips the webhook.
6. **`sideEffects` (required in v1)**: Must be `None` or `NoneOnDryRun` (suppressing out-of-band mutations when `dryRun: true`).
7. **`timeoutSeconds` (1-30s, default 10s)**: Bounds webhook call latency before `failurePolicy` triggers.
8. **Reserved Names**: Configuration names must be valid DNS subdomains; names ending in `.static.k8s.io` are reserved for manifest-based admission control.

## 3. Operational Practices and Spec-Gen Implications

- Keep validating webhooks free of side effects and avoid self-triggering loops (e.g., a webhook that emits `Event` objects matching its own rules).
- Pair `MutatingWebhookConfiguration` (`failurePolicy: Ignore` during rollout) with a `ValidatingWebhookConfiguration` (or `ValidatingAdmissionPolicy`) that enforces final invariants after all mutations settle.
- Specs modeling admission controllers must preserve the exact three-way `matchConditions` short-circuit semantics (`any false` -> skip; `all true` -> call; `error` -> `failurePolicy`).
  - Kubernetes Documentation: _Dynamic Admission Control_ (`https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/`).
  - Kubernetes Documentation: _Admission Webhook Good Practices_ (`https://kubernetes.io/docs/concepts/cluster-administration/admission-webhooks-good-practices/`).
