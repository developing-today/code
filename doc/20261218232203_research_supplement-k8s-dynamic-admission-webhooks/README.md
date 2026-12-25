# Research Supplement: Kubernetes Dynamic Admission Control (Admission Webhooks)

- **Batch**: `21513-b368` (`code-producer-seat`)
- **Track / Cells**: Track F (`F487`-`F489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Kubernetes Documentation, _Dynamic Admission Control_ (`admissionregistration.k8s.io/v1`) -- https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/

## 1. Admission Pipeline Ordering and Webhook Configuration (F487)

Dynamic admission control extends the Kubernetes API server via HTTP callbacks registered through `MutatingWebhookConfiguration` and `ValidatingWebhookConfiguration` (`admissionregistration.k8s.io/v1`):

- **Two-Phase Execution**: Mutating admission webhooks run first (and may return JSON Patch mutations); after all mutations and object schema validation complete, validating admission webhooks run in parallel and return `allowed: true/false` without mutating the object.
- **Core Webhook Fields**:
  - `admissionReviewVersions`: Ordered list of preferred `AdmissionReview` versions; if the API server supports none, calls fail subject to `failurePolicy`.
  - `timeoutSeconds`: Bounded to `1..30` seconds (default `10s`).
  - `reinvocationPolicy` (mutating only): Defaults to `Never` (called at most once per admission); `IfNeeded` allows reinvocation if a later mutating plugin modifies the object.
  - `failurePolicy`: `Fail` (default; reject request on timeout, non-2xx, or malformed response) or `Ignore` (skip webhook on error and allow request to proceed).

## 2. CEL `matchConditions`, Error Semantics, and API Server Authentication (F488)

- **CEL `matchConditions` Evaluation**:
  - The webhook is invoked only if **all** `matchConditions` evaluate to `true`.
  - If **any** condition evaluates to `false` (even if another condition errored), the webhook is skipped.
  - If a condition errors and none evaluated to `false`, `failurePolicy: Fail` rejects the request without calling the webhook, while `failurePolicy: Ignore` skips it.
- **Webhook Authentication**: API servers can authenticate to webhook endpoints via mTLS or webhook-bound `TokenRequest` tokens referencing the webhook configuration (`boundObjectRef`, `admissionReviewAPIGroups` attestation, max `600s` expiration).

## 3. Spec-Gen Invariants and Test Targets (F489)

- **Dynamic Admission Webhook Test Targets**:
  1. Verify a webhook with `failurePolicy: Fail` rejects admission on HTTP `500`, invalid patch JSON, or timeout exceeding `timeoutSeconds`, while `failurePolicy: Ignore` permits the request.
  2. Verify `matchConditions` short-circuits to skip when any predicate evaluates `false`, even if another predicate raises a runtime CEL error.
  3. Verify mutating webhooks run before schema validation and validating webhooks observe the final post-mutation object.
  4. Verify `timeoutSeconds` values outside `1..30` are rejected at configuration admission time.
- **Primary Source**: Kubernetes Documentation, *Dynamic Admission Control* (`admissionregistration.k8s.io/v1`) -- https://kubernetes.io/docs/reference/access-authn-authz/extensible-admission-controllers/
