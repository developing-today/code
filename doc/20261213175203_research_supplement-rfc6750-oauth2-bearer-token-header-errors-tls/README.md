# Research Supplement: RFC 6750 -- OAuth 2.0 Bearer Token Usage

- **Batch**: `21513-b120` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E157`-`E159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes HTTP bearer-token transport rules, `WWW-Authenticate` error responses, and modern security hardening from [RFC 6750: The OAuth 2.0 Authorization Framework: Bearer Token Usage](https://www.rfc-editor.org/rfc/rfc6750.html) and [RFC 9700: Best Current Practice for OAuth 2.0 Security](https://www.rfc-editor.org/info/rfc9700/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Mandatory TLS & Token Transmission Methods

- **Mandatory TLS**: Because a bearer token grants access to any party in possession of it without proof-of-possession, RFC 6750 mandates **TLS** for all protected-resource requests carrying bearer tokens.
- **`Authorization: Bearer <token>` (Preferred)**: Clients transmit the token in the HTTP `Authorization` request header (`Authorization: Bearer <token>`). Resource servers MUST support this method.
- **Query Parameter Prohibition**: Although RFC 6750 Section 2.3 originally described `access_token` in the URI query string as a last resort, query strings leak into proxy logs, web server access logs, browser history, and `Referer` headers; modern OAuth Security BCP (RFC 9700) forbids transmitting access tokens in URI query parameters.

### 2.2 `WWW-Authenticate` Error Codes & HTTP Status Mapping

When a protected resource request fails authentication or authorization, RFC 6750 Section 3.1 defines three standard error codes returned in the `WWW-Authenticate: Bearer ...` response header:

- **`invalid_request` (`HTTP 400 Bad Request`)**: Missing required parameter, unsupported parameter/value, or multiple token transmission methods used simultaneously.
- **`invalid_token` (`HTTP 401 Unauthorized`)**: The access token is expired, revoked, malformed, or otherwise invalid (clients may respond by refreshing or re-requesting a token).
- **`insufficient_scope` (`HTTP 403 Forbidden`)**: The request requires higher privileges than granted by the token; the response SHOULD include the `scope` attribute indicating the scope required to access the resource.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                                                   | Guardrail                                                                                                                 |
| ----------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| Access token leakage into access logs and `Referer` headers | Passing bearer tokens in `?access_token=...` query parameters                                                                | Accept bearer tokens strictly via the `Authorization: Bearer` header and reject query-string tokens per RFC 9700          |
| Clients stuck in infinite token-refresh loops               | Returning `401 invalid_token` when the token is valid but lacks the required scope                                           | Return `403 Forbidden` with `WWW-Authenticate: Bearer error="insufficient_scope", scope="..."` for authorization failures |
| Token replay over plaintext internal hops                   | Terminating TLS at an edge proxy and forwarding bearer tokens over untrusted plaintext links without mTLS/sender constraints | Enforce end-to-end TLS and consider sender-constrained tokens (DPoP or mTLS) for high-privilege APIs                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6750: The OAuth 2.0 Authorization Framework: Bearer Token Usage -- RFC Editor](https://www.rfc-editor.org/rfc/rfc6750.html)
- [RFC 9700: Best Current Practice for OAuth 2.0 Security -- RFC Editor](https://www.rfc-editor.org/info/rfc9700/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Access token leakage into access logs and `Referer` headers | Passing bearer tokens in `?access_token=...` query parameters | Accept bearer tokens strictly via the `Authorization: Bearer` header and reject query-string tokens per RFC 9700 |
  | Clients stuck in infinite token-refresh loops | Returning `401 invalid_token` when the token is valid but lacks the required scope | Return `403 Forbidden` with `WWW-Authenticate: Bearer error="insufficient_scope", scope="..."` for authorization failures |
  | Token replay over plaintext internal hops | Terminating TLS at an edge proxy and forwarding bearer tokens over untrusted plaintext links without mTLS/sender constraints | Enforce end-to-end TLS and consider sender-constrained tokens (DPoP or mTLS) for high-privilege APIs |
