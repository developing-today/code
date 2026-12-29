# Research Supplement: JWT Profile for OAuth 2.0 Access Tokens (`RFC 9068`)

- **Batch**: `21513-b100` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E130`-`E132`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9068: JSON Web Token (JWT) Profile for OAuth 2.0 Access Tokens](https://www.rfc-editor.org/info/rfc9068/) (October 2021, V. Bertocci) and cross-API audience-confusion lessons from [GHSA-p2fr-6hmx-4528 (RFC 9068 / RFC 8707 Audience Enforcement)](https://github.com/better-auth/better-auth/security/advisories/GHSA-p2fr-6hmx-4528). RFC 9068 standardizes interoperable self-contained JWT access tokens across authorization servers and resource servers.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Header & Mandatory Signing Rules

- **Explicit Typing (`at+jwt`)**: RFC 9068 defines the `application/at+jwt` media type (`typ: "at+jwt"` in the JOSE header) so resource servers can strictly distinguish OAuth 2.0 access tokens from OpenID Connect ID tokens (`typ: "JWT"`) and prevent token-confusion attacks.
- **Signing Mandatory (`alg: "none"` Forbidden)**: JWT access tokens **MUST** be signed and **MUST NOT** use `"none"` as the signing algorithm. Asymmetric cryptography is **RECOMMENDED** so resource servers can validate signatures via AS metadata / JWKS without sharing symmetric keys.

### 2.2 Required Claims & Authentication Context (Section 2.2)

- **Required Claims**: `iss`, `exp`, `aud`, `sub`, `client_id`, `iat`, and `jti` (RFC 7519 Section 4.1.7).
- **Authentication Information Claims (Section 2.2.1)**: Optional `auth_time`, `acr`, and `amr` claims (from OpenID Connect Core) reflect the authentication event enforced prior to the authorization response; their values **remain fixed** across all access tokens derived from that authorization response (including tokens minted later via refresh tokens or token exchange).
- **Validation & Clock Skew**: Resource servers **MUST** verify the signature using keys published by the authorization server, confirm current time is before `exp` (with at most a few minutes of clock-skew leeway), and validate `aud` strictly matches the resource server's own identifier.

### 2.3 Security & Privacy Considerations

- **Shared JWKS Blast Radius**: Because resource servers generally validate JWT access tokens against any signing key published in the AS's JWKS metadata, compromising _any_ published signing key allows forging access tokens unless key usage/rotation is tightly segmented.
- **Cross-Request Correlation**: Reusing the same JWT access token exposes identical `sub` and `jti` claims across calls; privacy-sensitive clients requiring unlinkability must obtain fresh tokens per request where supported.

## 3. Architecture & Security Guardrails

| Hazard                                            | Root Cause                                                                          | Guardrail                                                                                                      |
| ------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| OIDC ID token accepted as an API access token     | Resource server ignores JOSE `typ` header or accepts any signed JWT from the issuer | Require `typ` to match `at+jwt` (or `application/at+jwt`) and verify `aud` equals the API's resource indicator |
| Cross-API token replay (confused deputy)          | Missing or overly broad `aud` claim across multiple resource servers                | Bind `aud` per RFC 8707 Resource Indicators and reject tokens whose `aud` does not match this resource server  |
| Forgery via `"alg": "none"` or stale signing keys | Verifier accepts unsigned JWTs or fails to retire compromised JWKS keys             | Hard-reject `alg: "none"`, pin expected asymmetric algorithms, and rotate/prune AS JWKS promptly               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9068: JSON Web Token (JWT) Profile for OAuth 2.0 Access Tokens -- RFC Editor](https://www.rfc-editor.org/info/rfc9068/)
- [GHSA-p2fr-6hmx-4528: Access Tokens Targeting Unauthorized APIs (RFC 9068 / RFC 8707)](https://github.com/better-auth/better-auth/security/advisories/GHSA-p2fr-6hmx-4528)
- **Shared JWKS Blast Radius**: Because resource servers generally validate JWT access tokens against any signing key published in the AS's JWKS metadata, compromising _any_ published signing key allows forging access tokens unless key usage/rotation is tightly segmented.
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | OIDC ID token accepted as an API access token | Resource server ignores JOSE `typ` header or accepts any signed JWT from the issuer | Require `typ` to match `at+jwt` (or `application/at+jwt`) and verify `aud` equals the API's resource indicator |
  | Cross-API token replay (confused deputy) | Missing or overly broad `aud` claim across multiple resource servers | Bind `aud` per RFC 8707 Resource Indicators and reject tokens whose `aud` does not match this resource server |
  | Forgery via `"alg": "none"` or stale signing keys | Verifier accepts unsigned JWTs or fails to retire compromised JWKS keys | Hard-reject `alg: "none"`, pin expected asymmetric algorithms, and rotate/prune AS JWKS promptly |
