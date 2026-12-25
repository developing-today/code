# Research Supplement: Kubernetes Structured Authorization Configuration (F496-F498)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b375` / `F496-F498` (Track F)
- **Primary Sources**:
  - Kubernetes Reference Documentation, _Authorization_: https://kubernetes.io/docs/reference/access-authn-authz/authorization/
  - Kubernetes Blog (v1.30), _Multi-Webhook and Modular Authorization Made Much Easier_ (KEP-3221): https://kubernetes.io/blog/2024/04/26/multi-webhook-and-modular-authorization-made-much-easier/
  - Kubernetes API Reference, _kube-apiserver Configuration (v1beta1)_: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1beta1/

## 1. Motivation and Configuration Model

Prior to KEP-3221 (introduced in Kubernetes v1.29 and refined in v1.30+), `kube-apiserver` authorization was configured via `--authorization-mode` CLI flags, permitting at most one `Webhook` authorizer in the chain with limited failure control. `AuthorizationConfiguration` replaces flag-only configuration with a declarative file specifying an ordered `authorizers` list (`[]AuthorizerConfiguration`).

Key structural rules:

- Multiple `Webhook` entries may appear in explicit precedence order within `authorizers`.
- Non-webhook built-in authorizer types (such as `Node`, `RBAC`, `ABAC`) may appear at most once each.
- Mixing `--authorization-config` with legacy `--authorization-mode` or webhook CLI flags causes `kube-apiserver` to fail startup immediately with an error.

## 2. Per-Webhook Controls and CEL Pre-Filtering

Each webhook authorizer entry supports explicit operational controls:

- **Timeouts and Failure Policy**: Per-webhook timeout settings and explicit `failurePolicy` (allowing fail-closed `Deny` or `NoOpinion` behavior on webhook transport/timeout errors).
- **CEL `matchConditions`**: Up to **64** Common Expression Language (CEL) pre-filter expressions per webhook to avoid unnecessary external calls.
  - An empty `matchConditions` list matches all requests.
  - Evaluation order: if at least one `matchCondition` evaluates to `FALSE`, the webhook is skipped; if **all** `matchConditions` evaluate to `TRUE`, the webhook is invoked.

## 3. Dynamic Reloading and Conditional Authorization

### 3.1 Automatic Configuration Reload

`kube-apiserver` automatically reloads the authorization configuration file when filesystem change events are observed and also polls on a **60-second** schedule if no change event is delivered, enabling policy updates without restarting the API server.

### 3.2 Conditional Authorization and Deferred Admission Enforcement

Kubernetes authorization also supports conditional authorization spanning authorization and admission phases:

- An authorizer can return deferred conditions (for example, allowing `PersistentVolumeClaim` creation only when `spec.storageClassName` matches a policy).
- The `AuthorizationConditionsEnforcer` admission controller evaluates returned conditions against the fully mutated request and stored objects; custom condition types can delegate evaluation via `AuthorizationConditionsReview` callbacks configured under `AuthorizationConfiguration.conditionsReview`.
- **Error Semantics**: If an authorizer sets `evaluationError` (e.g., malformed expression or timed-out lookup), evaluation continues to subsequent authorizers; if none allows or denies, the request fails with `500 Internal Server Error`. Authorizers wanting a clean `403 Forbidden` must return `Deny` with a non-empty `reason` and no `evaluationError`.

## 4. Architecture and Verification Notes

- Always place narrow, high-trust authorizers or `matchConditions`-scoped deny webhooks before broad allow webhooks to preserve least-privilege precedence.
- Validate CEL `matchConditions` against both resource and non-resource request attributes before rolling out fail-closed `Deny` policies.
- Monitor API server reload metrics and startup flags to ensure legacy `--authorization-mode` flags are never combined with `--authorization-config`.
  - Kubernetes Reference Documentation, *Authorization*: https://kubernetes.io/docs/reference/access-authn-authz/authorization/
  - Kubernetes Blog (v1.30), *Multi-Webhook and Modular Authorization Made Much Easier* (KEP-3221): https://kubernetes.io/blog/2024/04/26/multi-webhook-and-modular-authorization-made-much-easier/
  - Kubernetes API Reference, *kube-apiserver Configuration (v1beta1)*: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1beta1/
