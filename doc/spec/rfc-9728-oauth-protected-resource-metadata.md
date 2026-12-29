# RFC 9728: OAuth 2.0 Protected Resource Metadata

## Document Metadata

| Field                | Value                                    |
| -------------------- | ---------------------------------------- |
| RFC Number           | RFC 9728                                 |
| Title                | OAuth 2.0 Protected Resource Metadata    |
| Category             | Standards Track (Proposed Standard)      |
| Published            | April 2025                               |
| Authors              | M.B. Jones, P. Hunt, A. Parecki          |
| Working Group / Area | OAUTH / Security (SEC)                   |
| Stream               | IETF                                     |
| DOI                  | 10.17487/RFC9728                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9728/ |

## 1. Overview and Scope

RFC 9728 specifies a standardized JSON metadata format and discovery protocol for OAuth 2.0 protected resources, completing the metadata triad alongside OAuth 2.0 Dynamic Client Registration (RFC 7591) and OAuth 2.0 Authorization Server Metadata (RFC 8414). It enables OAuth clients to discover how to interact with a protected resource -- including which authorization servers issue tokens for it, supported scopes, token presentation mechanisms (Bearer, DPoP, mTLS), and signing keys -- without out-of-band static configuration.

## 2. Metadata Discovery and Well-Known URI Construction

A protected resource is identified by an `https` URI (the **Resource Identifier**, with no fragment component). Clients retrieve its metadata via an HTTP `GET` request returning `200 OK` with `Content-Type: application/json`.

### 2.1 Well-Known URI Insertion Rule

RFC 9728 registers the `oauth-protected-resource` well-known URI suffix (RFC 8615). To support multi-tenant hosts serving distinct protected resources under different path prefixes, the suffix `/.well-known/oauth-protected-resource` is inserted **between the host component and the path/query component** of the Resource Identifier:

- If the Resource Identifier has **no path** (e.g., `https://resource.example.com`):
  `https://resource.example.com/.well-known/oauth-protected-resource`
- If the Resource Identifier has a **path** (e.g., `https://resource.example.com/resource1`):
  `https://resource.example.com/.well-known/oauth-protected-resource/resource1`
- Trailing `/` directly after the host is stripped when a path/query component follows, avoiding double slashes.

### 2.2 Dynamic Discovery via `WWW-Authenticate`

When a protected resource rejects an unauthenticated or insufficient request (for example, `401 Unauthorized`), it MAY include the `resource_metadata` authentication parameter in the `WWW-Authenticate` response header pointing directly to the metadata document URL. This parameter is compatible with `Bearer`, `DPoP` (RFC 9449), and step-up parameters such as `max_age` (RFC 9470), and also lets servers trigger client metadata refresh when authorization requirements change.

## 3. Registered Metadata Parameters (IANA Registry)

RFC 9728 establishes the IANA **OAuth Protected Resource Metadata** registry (Specification Required, expert review via `oauth-ext-review@ietf.org`) and registers 15 initial parameters:

| Parameter                                    | Requirement | Type / Semantics                                                                                               |
| -------------------------------------------- | ----------- | -------------------------------------------------------------------------------------------------------------- |
| `resource`                                   | REQUIRED    | Protected resource's `https` Resource Identifier URI                                                           |
| `authorization_servers`                      | OPTIONAL    | JSON array of OAuth Authorization Server issuer identifiers (RFC 8414) trusted by this resource                |
| `jwks_uri`                                   | OPTIONAL    | `https` URL of the resource's JWK Set; keys MUST include `use` if both signing and encryption keys are present |
| `scopes_supported`                           | RECOMMENDED | JSON array of OAuth 2.0 `scope` values understood by the resource                                              |
| `bearer_methods_supported`                   | OPTIONAL    | Subset of `["header", "body", "query"]` (or `[]` if bearer tokens are not supported)                           |
| `resource_signing_alg_values_supported`      | OPTIONAL    | JWS `alg` values supported for signing resource responses; `"none"` MUST NOT be used                           |
| `resource_name`                              | RECOMMENDED | Human-readable display name; supports BCP 47 `#lang` tag variants (e.g., `resource_name#en`)                   |
| `resource_documentation`                     | OPTIONAL    | URL of developer documentation for the protected resource (supports `#lang`)                                   |
| `resource_policy_uri`                        | OPTIONAL    | URL of the resource's data/privacy policy (supports `#lang`)                                                   |
| `resource_tos_uri`                           | OPTIONAL    | URL of the resource's terms of service (supports `#lang`)                                                      |
| `tls_client_certificate_bound_access_tokens` | OPTIONAL    | Boolean (default `false`); indicates support for mTLS certificate-bound tokens (RFC 8705)                      |
| `authorization_details_types_supported`      | OPTIONAL    | JSON array of Rich Authorization Requests `type` values (RFC 9396)                                             |
| `dpop_signing_alg_values_supported`          | OPTIONAL    | JWS `alg` values supported for DPoP proofs (RFC 9449)                                                          |
| `dpop_bound_access_tokens_required`          | OPTIONAL    | Boolean (default `false`); true if resource requires DPoP-bound access tokens                                  |
| `signed_metadata`                            | OPTIONAL    | JWS Compact Serialization JWT containing signed metadata claims and `iss`                                      |

RFC 9728 also registers `protected_resources` in the existing IANA **OAuth Authorization Server Metadata** registry (RFC 8414), allowing an authorization server to advertise the protected resources it serves.

## 4. Strict Validation and Signed Metadata Precedence

- **Exact `resource` matching**: Upon retrieving a metadata document, the client MUST verify that the returned `resource` value matches the expected Resource Identifier (or request URL context) **exactly, code-point-for-code-point, with no Unicode normalization**. Any mismatch MUST cause the client to reject the metadata to prevent resource impersonation and mix-up attacks.
- **Signed metadata (`signed_metadata`)**: When present, `signed_metadata` is a JWS Compact Serialization JWT that MUST contain an `iss` claim and MUST NOT contain a nested `signed_metadata` claim. Claims inside a verified `signed_metadata` JWT take strict precedence over plain JSON members in the outer document.

## 5. Security and Caching Considerations

- **Transport security**: All metadata retrieval and `jwks_uri` fetches MUST use TLS conforming to BCP 195 and RFC 9525 server identity verification.
- **Audience restriction**: Clients discovering multiple authorization servers SHOULD bind requested tokens to the exact `resource` identifier using Resource Indicators (RFC 8707) so a compromised resource cannot replay tokens against another resource.
- **SSRF mitigation**: Because `WWW-Authenticate` `resource_metadata` URLs may originate from untrusted servers, clients and backend-for-frontend proxies MUST apply OWASP SSRF defenses (restricting scheme to `https`, blocking link-local/private/loopback IP ranges, validating host alignment).
- **Phishing resistance**: Human-readable fields (`resource_name`, `resource_policy_uri`, `resource_tos_uri`) are self-asserted unless cryptographically attested via `signed_metadata`; UIs MUST NOT treat them as verified identities.
- **HTTP caching**: Protected resources SHOULD emit standard HTTP caching headers (such as `Cache-Control: max-age=...`, RFC 9111) to limit discovery overhead while permitting timely rotation.

## 6. Implementation Guidance

- Implement well-known path insertion cleanly for both root and path-scoped resource identifiers without double slashes or trailing-slash ambiguity.
- Enforce exact string equality (`returned_metadata["resource"] == expected_resource`) before trusting `authorization_servers` or `scopes_supported`.
- When supporting `signed_metadata`, verify the JWS signature and `iss` trust anchor first, reject nested `signed_metadata`, and overlay verified claims over outer JSON fields.
