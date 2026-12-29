# Research Supplement: Kubernetes KEP-3331 -- Structured Authentication Configuration

- **Batch**: `21513-b445` (`offset-producer-seat`)
- **Cells**: `F589-F591` (Track F -- Kubernetes Control-Plane & SIG Auth Enhancements)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [KEP-3331: Structured authentication config](https://www.kubernetes.dev/resources/keps/3331/) (Kubernetes SIG Auth)
  - [Kubernetes Blog (v1.30): Structured Authentication Configuration Moves to Beta](https://kubernetes.io/blog/2024/04/25/structured-authentication-moves-to-beta/)

## 1. Motivation and Flag Migration

Historically, `kube-apiserver` OIDC authentication was configured via flat `--oidc-*` CLI flags, limiting clusters to a single OIDC issuer and requiring API server restarts for configuration changes. KEP-3331 introduces a versioned `AuthenticationConfiguration` file passed via `--authentication-config` (Beta and enabled by default in Kubernetes v1.30; mutually exclusive with legacy `--oidc-*` flags).

## 2. Core Capabilities

- **Multiple Simultaneous JWT Authenticators**: Clusters can configure multiple identity providers (e.g., Okta, Keycloak, GitLab) directly in `kube-apiserver` without deploying an intermediate OIDC multiplexer such as Dex.
- **Dynamic Configuration Reload**: Modifying the `AuthenticationConfiguration` file applies authenticator additions, removals, or updates without restarting `kube-apiserver`.
- **Any JWT-Compliant Token**: Accepts any JWT-compliant token meeting the required claim contract, including issuers that do not host standard OpenID Connect discovery at the issuer URL (via explicit `issuer.discoveryURL`).
- **Multiple Audiences per Authenticator**: A single JWT authenticator can accept multiple client audiences (for example, distinct OAuth clients for `kubectl` and a cluster dashboard).
- **CEL Claim Mapping & Validation**: Common Expression Language (CEL) expressions map token claims to Kubernetes `username`, `groups`, and `extra` attributes and enforce `claimValidationRules` (such as domain restrictions or bounded token lifetimes like `claims.exp - claims.nbf <= 86400`).

## 3. Verification & Design Takeaways for Spec-Gen

- Control-plane config linters should reject configurations combining `--authentication-config` with legacy `--oidc-*` CLI flags.
- Security conformance suites should validate CEL `claimValidationRules` rejection paths, multi-audience matching, and safe reload behavior when an updated authentication config fails validation.
