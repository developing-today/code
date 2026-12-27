# RFC 9701: JSON Web Token (JWT) Response for OAuth Token Introspection

## Metadata

- **RFC**: [RFC 9701](https://www.rfc-editor.org/info/rfc9701/)
- **Title**: JSON Web Token (JWT) Response for OAuth Token Introspection
- **Status**: Proposed Standard (Internet Standards Track)
- **Published**: January 2025
- **Authors**: T. Lodderstedt, Ed., V. Dzhuvinov
- **Working Group**: Web Authorization Protocol (OAUTH), Security Area (SEC)
- **DOI**: `https://doi.org/10.17487/RFC9701`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

RFC 9701 extends OAuth 2.0 Token Introspection (RFC 7662) so an Authorization Server (AS) can return a cryptographically secured JSON Web Token (JWT, RFC 7519) instead of a plain JSON object. While RFC 7662 enables interoperable opaque access tokens, regulated or high-assurance deployments (such as resource servers issuing qualified electronic signature certificates from verified user data) require cryptographic non-repudiation and integrity proving the AS issued the introspection response for a specific Resource Server (RS). RFC 9701 defines the `application/token-introspection+jwt` media type, the encapsulated `token_introspection` JWT claim, mandatory caller authentication, and client/server metadata for JWS signing and JWE encryption.

## 2. Resource Server Management and Request Rules (Sections 3, 4)

- **Mandatory RS Authentication**: Unlike RFC 7662 Section 2.1 (which permits unauthenticated or non-identifying bearer tokens), an AS compliant with RFC 9701 MUST authenticate every caller at the token introspection endpoint (using OAuth client authentication such as `private_key_jwt` or an RS-identifying access token) and MUST reject unauthenticated requests with HTTP `400` to prevent downgrade to plain RFC 7662 behavior.
- **Audience & Entitlement Checks**: The AS MUST verify that the calling RS is an authorized audience for the introspected token and restrict RS credentials to required endpoints (e.g., introspection only). Resource servers may be provisioned via Dynamic Client Registration (RFC 7591) with `client_id`, `token_endpoint_auth_method`, `jwks`/`jwks_uri`, and optional consent metadata (`client_name`, `client_uri`, `contacts`, `tos_uri`, `policy_uri`).
- **Content Negotiation**: The RS requests a JWT introspection response by sending `Accept: application/token-introspection+jwt` on the `POST` introspection request (`Content-Type: application/x-www-form-urlencoded`).

## 3. JWT Response Structure (Section 5)

The AS responds with `Content-Type: application/token-introspection+jwt` and a JWS-signed JWT (or a Nested JWT signed then JWE-encrypted per RFC 7519):

- **JOSE Header**: MUST set `typ` to `"token-introspection+jwt"` (alongside `alg` and optional `kid`).
- **Required Top-Level JWT Claims**:
  - `iss`: Issuer URL of the Authorization Server.
  - `aud`: Identifier of the Resource Server receiving the response.
  - `iat`: NumericDate timestamp when the introspection response was created.
  - `token_introspection`: JSON object encapsulating all RFC 7662 Section 2.2 introspection response members (and any service-specific or registered extension claims).
- **Inactive or Unauthorized Tokens**: If the access token is invalid, expired, revoked, or not intended for the calling RS, `token_introspection` MUST contain `{"active": false}` and MUST NOT contain any other members.
- **Scope Minimization**: The AS SHOULD narrow `token_introspection.scope` to scopes relevant to the calling RS.
- **Anti-Confusion Claim Rule**: The top-level JWT SHOULD NOT include `sub` or `exp` claims so it cannot be mistaken for or replayed as a JWT access token.

## 4. Client and Authorization Server Metadata (Sections 6, 7)

| Scope                  | Metadata Parameter                              | Default / Semantics                                                                                                                               |
| :--------------------- | :---------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------ |
| Client (RFC 7591)      | `introspection_signed_response_alg`             | Optional JWS `alg` (RFC 7518) for signing responses; defaults to `RS256` if omitted                                                               |
| Client (RFC 7591)      | `introspection_encrypted_response_alg`          | Optional JWE `alg` for content key encryption; no encryption if omitted; if combined with signing, produces a Nested JWT (sign then encrypt)      |
| Client (RFC 7591)      | `introspection_encrypted_response_enc`          | Optional JWE `enc` for content encryption; defaults to `A128CBC-HS256` if omitted; MUST NOT be set without `introspection_encrypted_response_alg` |
| AS Metadata (RFC 8414) | `introspection_signing_alg_values_supported`    | Optional JSON array of supported JWS `alg` values                                                                                                 |
| AS Metadata (RFC 8414) | `introspection_encryption_alg_values_supported` | Optional JSON array of supported JWE `alg` values                                                                                                 |
| AS Metadata (RFC 8414) | `introspection_encryption_enc_values_supported` | Optional JSON array of supported JWE `enc` values                                                                                                 |

## 5. Security, Privacy, and IANA Considerations (Sections 8-10)

- **Cross-JWT Confusion (Section 8.1)**: Because top-level `iss` and `aud` resemble JWT access tokens, RS implementations MUST validate the JWT `typ` header on received access tokens, verify required access-token claims, and apply replay countermeasures per BCP 240 (RFC 9700) and BCP 225 (RFC 8725).
- **Transport & Leakage (Section 8.2)**: The AS MUST use TLS 1.2 or higher per BCP 195 (RFC 9325) and MUST require caller authentication on all introspection requests.
- **Privacy (Section 9)**: Because introspection responses can carry PII, the AS MUST enforce a valid legal basis (e.g., user consent, contract, or 1st-party policy) bound to the token scope and RS identity. Because introspection reveals to the AS when a client accesses an RS, deployments where that tracking is unacceptable MUST carry token data directly inside the access token instead.
- **IANA Registrations (Section 10)**:
  - Media Type: `application/token-introspection+jwt` (Common usage).
  - JWT Claim: `token_introspection` (Token introspection response).
  - OAuth Dynamic Client Registration Metadata: `introspection_signed_response_alg`, `introspection_encrypted_response_alg`, `introspection_encrypted_response_enc`.
  - OAuth Authorization Server Metadata: `introspection_signing_alg_values_supported`, `introspection_encryption_alg_values_supported`, `introspection_encryption_enc_values_supported`.

## 6. Conformance Checklist

- [ ] AS enforces TLS 1.2+ and rejects unauthenticated introspection requests with HTTP `400`.
- [ ] JWT response sets HTTP `Content-Type` to `application/token-introspection+jwt` and JOSE `typ` to `"token-introspection+jwt"`.
- [ ] Top-level JWT includes `iss`, `aud`, `iat`, and `token_introspection`, and omits top-level `sub` and `exp`.
- [ ] Inactive or wrong-audience tokens return `{"active": false}` with no additional `token_introspection` members.
- [ ] Combined signing and encryption produces a Nested JWT (JWS inside JWE), and `introspection_encrypted_response_enc` is rejected if `introspection_encrypted_response_alg` is absent.
