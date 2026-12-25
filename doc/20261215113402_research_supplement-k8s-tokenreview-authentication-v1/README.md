# Track F Research Supplement: Kubernetes `TokenReview` (`authentication.k8s.io/v1`)

- **Cells**: `F268`, `F269`, `F270`
- **Batch**: `21513-b204` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Resource Role and Endpoint Semantics (F268)

`TokenReview` (`apiVersion: authentication.k8s.io/v1`, `kind: TokenReview`) is a non-persisted review resource submitted via `POST /apis/authentication.k8s.io/v1/tokenreviews` to authenticate an opaque bearer token to a known Kubernetes user identity.

- **`spec.token`** (`string`): The opaque bearer token being evaluated (for example, a projected ServiceAccount JWT or an external webhook-validated bearer token).
- **`spec.audiences`** (`[]string`, optional): Identifiers representing the resource server(s) to which the token was presented. Audience-aware authenticators verify that the token was intended for at least one listed audience. When omitted, validation defaults to the audience of the Kubernetes API server.

## 2. Audience Intersection and Verification Rules (F269)

The server populates `status` (`TokenReviewStatus`) with the authentication outcome:

- **`status.authenticated`** (`bool`): `true` when the token maps to a known user; `false` otherwise.
- **`status.audiences`** (`[]string`): Audience identifiers chosen by the authenticator from the intersection of `spec.audiences` and the token's own audiences.
  - Callers that supply `spec.audiences` MUST verify that at least one compatible identifier is returned in `status.audiences` to confirm the `TokenReview` server is audience-aware rather than silently ignoring `spec.audiences`.
  - If `status.authenticated` is `true` and `status.audiences` is empty, the token was validated against the Kubernetes API server's default audience.
- **`status.user`** (`UserInfo`): Populated when authenticated with `username`, `uid` (unique across time if a user name is recreated), `groups`, and `extra` (multi-valued string map carrying metadata such as pod name/UID for bound tokens).
- **`status.error`** (`string`): Explains why the token could not be checked (distinguishing backend lookup errors from simple unauthenticated tokens).

## 3. Caching and Operational Considerations (F270)

- **Webhook Authenticator Caching**: In `kube-apiserver`, the webhook token authenticator caches `TokenReview` results (`--authentication-token-webhook-cache-ttl`, default 2 minutes), reducing round trips at the cost of delayed revocation visibility.
- **Least-Privilege Access**: Callers invoking `TokenReview` only need `create` permission on `tokenreviews` in `authentication.k8s.io`; they never need read access to cluster signing keys.
- **Separation from Authorization**: `TokenReview` answers identity ("who is this bearer token?"); callers follow up with `SubjectAccessReview` or `SelfSubjectAccessReview` (`authorization.k8s.io/v1`) to enforce RBAC permissions.

## Sources

- Kubernetes API Reference, _TokenReview (`authentication.k8s.io/v1`)_: https://kubernetes.io/docs/reference/kubernetes-api/definitions/token-review-v1-authentication/
- Kubernetes Documentation, _Authenticating -- Webhook Token Authentication_: https://kubernetes.io/docs/reference/access-authn-authz/authentication/
- Kubernetes API Reference, _TokenReview (`authentication.k8s.io/v1`)_: https://kubernetes.io/docs/reference/kubernetes-api/definitions/token-review-v1-authentication/
- Kubernetes Documentation, _Authenticating -- Webhook Token Authentication_: https://kubernetes.io/docs/reference/access-authn-authz/authentication/
