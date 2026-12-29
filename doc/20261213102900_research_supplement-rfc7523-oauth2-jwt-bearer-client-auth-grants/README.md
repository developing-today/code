# Research Supplement: OAuth 2.0 JWT Bearer Client Authentication & Authorization Grants (`RFC 7523`)

- **Batch**: `21513-b105` (`code-producer-seat`)
- **Track / Cells**: Track E (`E136`-`E138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the normative requirements for using JSON Web Tokens (JWTs) as OAuth 2.0 client authentication assertions and authorization grants from [RFC 7523: JSON Web Token (JWT) Profile for OAuth 2.0 Client Authentication and Authorization Grants](https://www.rfc-editor.org/info/rfc7523/) (May 2015), profiling the generic OAuth 2.0 Assertion Framework (`RFC 7521`).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Two Independent Token-Endpoint Bindings (Section 2)

RFC 7523 defines two orthogonal uses of a signed JWT assertion at the OAuth 2.0 token endpoint (distinct from JWT-formatted access tokens defined later in RFC 9068):

- **Authorization Grant (Section 2.1)**: Uses `grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer` with the `assertion` parameter carrying a single JWT. Can be used with or without client authentication.
- **Client Authentication (Section 2.2, `private_key_jwt`)**: Uses `client_assertion_type=urn:ietf:params:oauth:client-assertion-type:jwt-bearer` with `client_assertion` carrying a single JWT. Invalid client assertions MUST return the `invalid_client` error code.

### 2.2 Mandatory Claims & Validation Rules (Section 3)

Every JWT bearer assertion processed by an authorization server MUST satisfy:

- **`iss` (Issuer)**: Required unique identifier for the entity that issued the JWT.
- **`sub` (Subject)**: Required; for client authentication (Section 3.2), `sub` MUST equal the `client_id` of the OAuth client.
- **`aud` (Audience)**: Required; MUST identify the authorization server as an intended audience. Authorization servers MUST reject assertions whose `aud` does not match their expected identifier.
- **`exp` / `nbf` / `iat`**: `exp` is required and MUST be enforced (servers may reject tokens with `exp` unreasonably far in the future); `nbf` and `iat` are optional, and if present `nbf` MUST be enforced.
- **`jti` (JWT ID) & Replay Protection**: Optional in RFC 7523 Section 3, allowing authorization servers to track used `jti` values until `exp` to prevent assertion replay within its validity window.
- **Cryptographic Verification**: The JWT MUST be digitally signed or MAC-protected by the issuer, and the authorization server MUST reject invalid signatures or JWTs failing RFC 7519 validation.

## 3. Architecture & Operational Guardrails

| Hazard                                           | Root Cause                                                                  | Guardrail                                                                                                                       |
| ------------------------------------------------ | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Long-lived assertion replay                      | Issuing JWT assertions with long `exp` windows without tracking `jti`       | Keep assertion lifetimes short (e.g., <= 60 seconds) and cache used `jti` values until `exp`                                    |
| Cross-endpoint / cross-issuer confusion          | Accepting broad or unvalidated `aud` claims across multiple token endpoints | Require exact `aud` matching to the authorization server's issuer or token endpoint URI and reject unexpected audiences         |
| Conflating JWT assertions with JWT access tokens | Passing a client/grant assertion directly to a resource server API          | Treat RFC 7523 JWTs strictly as token-endpoint inputs and enforce distinct `typ` / `aud` separation from RFC 9068 access tokens |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7523: JSON Web Token (JWT) Profile for OAuth 2.0 Client Authentication and Authorization Grants -- RFC Editor](https://www.rfc-editor.org/info/rfc7523/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Long-lived assertion replay | Issuing JWT assertions with long `exp` windows without tracking `jti` | Keep assertion lifetimes short (e.g., <= 60 seconds) and cache used `jti` values until `exp` |
  | Cross-endpoint / cross-issuer confusion | Accepting broad or unvalidated `aud` claims across multiple token endpoints | Require exact `aud` matching to the authorization server's issuer or token endpoint URI and reject unexpected audiences |
  | Conflating JWT assertions with JWT access tokens | Passing a client/grant assertion directly to a resource server API | Treat RFC 7523 JWTs strictly as token-endpoint inputs and enforce distinct `typ` / `aud` separation from RFC 9068 access tokens |
