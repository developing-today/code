# Research Supplement: RFC 9701 -- JWT Response for OAuth Token Introspection

- **Track / Cells**: Track A (`A895-A897`)
- **Batch**: `21513-b676` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9701: JSON Web Token (JWT) Response for OAuth Token Introspection](https://www.rfc-editor.org/info/rfc9701/) (DOI: [10.17487/RFC9701](https://doi.org/10.17487/RFC9701))
- **Publication Metadata**: January 2025 | Proposed Standard | OAUTH WG (SEC Area) | Authors: T. Lodderstedt (Ed.), V. Dzhuvinov

## 1. Executive Scope

RFC 9701 extends OAuth 2.0 Token Introspection (RFC 7662) so an Authorization Server (AS) can return a cryptographically secured JSON Web Token (JWT, RFC 7519) instead of a plain JSON object. This gives a Resource Server (RS) non-repudiable cryptographic assurance that the AS issued the introspection assertions (critical for high-assurance or liability-bearing workflows such as issuing qualified electronic signature certificates from verified personal data).

## 2. Request and Response Contract (Sections 3-5)

- **Negotiation**: The RS sends an HTTP POST to the introspection endpoint with `Accept: application/token-introspection+jwt` and MUST authenticate itself (e.g., via `private_key_jwt` client assertion or RS-bound access token).
- **Mandatory Caller Authentication**: An RFC 9701-compliant AS MUST reject unauthenticated introspection requests with **HTTP 400** (preventing downgrade to unauthenticated RFC 7662 patterns and blocking unauthorized token data leakage).
- **Response Headers**: The AS returns `Content-Type: application/token-introspection+jwt` and sets the JWT `typ` header parameter to `token-introspection+jwt`.
- **Required Top-Level JWT Claims**:
  - `iss`: Issuer URL of the AS.
  - `aud`: Identifier of the calling RS.
  - `iat`: Creation timestamp of the introspection response.
  - `token_introspection`: Dedicated JSON object encapsulating all RFC 7662 Section 2.2 fields (`active`, `scope`, `sub`, `exp`, `client_id`, `jti`, and any registered extensions).
- **Inactive / Wrong-Audience Tokens**: If the token is invalid, expired, revoked, or not intended for the calling RS, the AS MUST set `token_introspection.active` to `false` and MUST omit all other members inside `token_introspection`.
- **Nested Signing + Encryption**: Responses are either JWS-signed (RFC 7515) or signed-then-encrypted as a Nested JWT (JWS inside JWE, RFC 7516).

## 3. Client and Authorization Server Metadata (Sections 6-7, 10)

RFC 9701 registers metadata parameters in IANA's OAuth Dynamic Client Registration (RFC 7591) and Authorization Server Metadata (RFC 8414) registries, plus the `application/token-introspection+jwt` media type and `token_introspection` JWT claim:

| Registry                | Parameter Name                                  | Purpose / Default                                                                           |
| ----------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------- |
| Dynamic Client Metadata | `introspection_signed_response_alg`             | JWS `alg` for signing (default: `RS256`)                                                    |
| Dynamic Client Metadata | `introspection_encrypted_response_alg`          | JWE `alg` for key encryption (default: none)                                                |
| Dynamic Client Metadata | `introspection_encrypted_response_enc`          | JWE `enc` for content encryption (default: `A128CBC-HS256`; MUST NOT be set without `_alg`) |
| AS Metadata             | `introspection_signing_alg_values_supported`    | Supported JWS signing `alg` list                                                            |
| AS Metadata             | `introspection_encryption_alg_values_supported` | Supported JWE key encryption `alg` list                                                     |
| AS Metadata             | `introspection_encryption_enc_values_supported` | Supported JWE content encryption `enc` list                                                 |

## 4. Security and Privacy Defenses (Sections 8-9)

1. **Cross-JWT Confusion Prevention**: Top-level `sub` and `exp` claims SHOULD be omitted from the outer JWT, all token attributes are isolated inside `token_introspection`, and `typ` is fixed to `token-introspection+jwt`. Resource servers MUST enforce `typ` validation on JWT access tokens and apply RFC 9700 (BCP 240) and RFC 8725 (BCP 225) replay/confusion countermeasures.
2. **Transport Confidentiality**: AS endpoints MUST enforce TLS 1.2+ per BCP 195 (RFC 9325).
3. **PII Governance & Correlation**: Because introspection responses can carry PII, the AS MUST verify legal basis (explicit consent, contract, or first-party policy) and scope-narrow responses to the calling RS. Deployments requiring unlinkability (preventing the AS from observing every RS access timestamp) must carry authorization data directly inside access tokens instead of introspecting online.
