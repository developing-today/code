# Research Supplement: Kubernetes Structured Authentication Configuration (F499-F501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b377` / `F499-F501` (Track F)
- **Primary Sources**:
  - Kubernetes Reference Documentation, _Authenticating_: https://kubernetes.io/docs/reference/access-authn-authz/authentication/
  - Kubernetes API Reference, _kube-apiserver Configuration (v1)_: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1/
  - Kubernetes API Reference, _kube-apiserver Configuration (v1beta1)_: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1beta1/

## 1. Configuration Model and Lifecycle

Structured Authentication Configuration (`AuthenticationConfiguration`, configured via `--authentication-config` on `kube-apiserver`) was introduced in Kubernetes v1.29 and graduated to **stable in v1.34**. Unlike legacy `--oidc-*` CLI flags (limited to a single OIDC issuer), `AuthenticationConfiguration` declares a `jwt` list (`[]JWTAuthenticator`) supporting multiple concurrent JWT authenticators with distinct `issuer.url` and `issuer.discoveryURL` values, plus optional `egressSelectorType` (`controlplane` or `cluster`).

- **Exact Discovery URL**: When `issuer.discoveryURL` is specified, the exact URL is fetched (including `/.well-known/openid-configuration` when required); the discovered `issuer` MUST match `issuer.url` and is used to validate the token's `iss` claim.
- **Dynamic Reloading**: `kube-apiserver` automatically reloads JWT authenticators whenever the configuration file is modified without requiring an API server restart.

## 2. CEL Claim Validation, Mapping, and User Validation

Each `JWTAuthenticator` evaluates tokens through three declarative stages using Common Expression Language (CEL):

1. **`claimValidationRules`**: Boolean CEL expressions operating on the `claims` map (e.g., `claims.?email_verified.orValue(true) == true` or nuanced audience set checks). Replaces and generalizes `--oidc-required-claim`.
2. **`claimMappings` (Required)**: Maps token claims into Kubernetes `UserInfo` fields (`username` [required], `uid`, `groups`, and `extra[].valueExpression`).
   - Unlike legacy `--oidc-username-claim` (which defaulted to `sub`), `AuthenticationConfiguration` performs **no defaulting** for `claim` or `prefix` -- both must be configured explicitly.
   - Empty string values inside mapped string arrays are filtered out.
3. **`userValidationRules`**: Boolean CEL expressions operating on the final `user` (`UserInfo`) object, logically ANDed together so all rules must return `true`. Commonly used to enforce cluster invariants such as `!user.username.startsWith('system:')` with a custom `message` logged on failure.

## 3. Architecture and Verification Notes

- Always include `userValidationRules` rejecting `system:` usernames and groups on external OIDC authenticators to prevent privilege escalation into built-in cluster roles.
- Explicitly set `username.claim` and `username.prefix` when migrating from legacy `--oidc-*` flags, since no implicit `sub` fallback applies.
  - Kubernetes Reference Documentation, *Authenticating*: https://kubernetes.io/docs/reference/access-authn-authz/authentication/
  - Kubernetes API Reference, *kube-apiserver Configuration (v1)*: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1/
  - Kubernetes API Reference, *kube-apiserver Configuration (v1beta1)*: https://kubernetes.io/docs/reference/config-api/apiserver-config.v1beta1/
