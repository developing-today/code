# Research Supplement: RFC 8707 Resource Indicators for OAuth 2.0

- **Batch**: `21513-b89` (`code-producer-seat`)
- **Track / Cells**: Track E (`E115`-`E117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement summarizes **RFC 8707: Resource Indicators for OAuth 2.0** (Campbell, Bradley, & Tschofenig; see [IETF Datatracker draft-ietf-oauth-resource-indicators-02](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-resource-indicators-02) and its adoption in modern multi-resource ecosystems such as [MCP Authorization Security Considerations](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations)). It documents how the `resource` parameter binds access tokens to explicit target resource servers (`aud`), preventing cross-API token replay and confused-deputy abuse.

## 2. Primary Specification & Grounded Mechanics

### 2.1 The `resource` Parameter Contract

- **Syntax**: The `resource` parameter value MUST be an **absolute URI** (RFC 3986 Section 4.3) identifying the target protected resource or service (for example, `https://api.example.com/payments/`). It MUST NOT include a fragment component and SHOULD omit query strings unless required to identify the resource.
- **Separation of Concerns (`aud` vs `scope`)**: Whereas `scope` expresses **what permissions/capabilities** are requested, `resource` explicitly names **where** (which resource server / audience) the resulting access token will be presented.
- **Multi-Endpoint Propagation**:
  - _Authorization Endpoint (and PAR)_: Signals the set of target resource(s) for the entire authorization grant (e.g., authorization code). Multiple `resource` parameters may be supplied as repeated form parameters (or a JSON array in JWT-secured authorization requests).
  - _Token Endpoint_: Requests an access token scoped specifically to a requested `resource` (which MUST be a subset of the resources authorized by the grant, refresh token, or client policy).

### 2.2 Audience (`aud`) Binding & `invalid_target` Error Semantics

- **Minting Audience-Restricted Tokens**: Upon validating `resource`, the Authorization Server narrows the granted scopes to those applicable to that resource server and writes the canonical resource identifier into the access token's `aud` claim (or associates it in introspection state for opaque tokens).
- **Rejection via `invalid_target`**: If the `resource` parameter is malformed, unknown, unauthorized for the client/grant, or omitted when server policy requires an explicit target, the Authorization Server MUST reject the request with OAuth error code **`invalid_target`**.
- **Single-Audience Best Practice**: Although RFC 8707 permits multiple `resource` values on an authorization request, issuing a **separate single-audience access token per resource server** (and rejecting multi-`resource` token requests with `invalid_target`) prevents a compromised Resource Server A from replaying the bearer token against Resource Server B.

### 2.3 Protection Against Token Replay & Token Passthrough

- Resource Servers MUST verify that their own canonical resource URI is present in the incoming token's `aud` claim (in addition to signature, issuer `iss`, expiration `exp`, and `scope`).
- As emphasized in [MCP Authorization Security Considerations](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations) (referencing RFC 8707 and RFC 9728 Section 7.4), strict `resource`-to-`aud` binding stops **token passthrough** -- an intermediary server cannot forward a client's token minted for itself to an unrelated downstream API.

## 3. Implementation & Security Checklist

| Requirement                                                                                  | Actor                | Failure Prevented                                                  |
| -------------------------------------------------------------------------------------------- | -------------------- | ------------------------------------------------------------------ |
| Send canonical absolute URI in `resource` on both `/authorize` and `/token`                  | OAuth Client         | Over-broad wildcard tokens accepted across multiple APIs           |
| Validate `resource` against registered resource servers; return `invalid_target` on mismatch | Authorization Server | Minting tokens for arbitrary attacker-controlled URIs              |
| Enforce single-resource `aud` per access token; require separate token requests per API      | Authorization Server | Compromised Resource Server A replaying token at Resource Server B |
| Strictly validate `aud == self_resource_uri` on every incoming request                       | Resource Server      | Cross-service token replay and confused-deputy token passthrough   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Resource Indicators for OAuth 2.0 (IETF Datatracker)](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-resource-indicators-02)
- [MCP Authorization Security Considerations (RFC 8707 & RFC 9728)](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization/security-considerations)
  - _Authorization Endpoint (and PAR)_: Signals the set of target resource(s) for the entire authorization grant (e.g., authorization code). Multiple `resource` parameters may be supplied as repeated form parameters (or a JSON array in JWT-secured authorization requests).
  - _Token Endpoint_: Requests an access token scoped specifically to a requested `resource` (which MUST be a subset of the resources authorized by the grant, refresh token, or client policy).
    | Requirement | Actor | Failure Prevented |
    | --- | --- | --- |
    | Send canonical absolute URI in `resource` on both `/authorize` and `/token` | OAuth Client | Over-broad wildcard tokens accepted across multiple APIs |
    | Validate `resource` against registered resource servers; return `invalid_target` on mismatch | Authorization Server | Minting tokens for arbitrary attacker-controlled URIs |
    | Enforce single-resource `aud` per access token; require separate token requests per API | Authorization Server | Compromised Resource Server A replaying token at Resource Server B |
    | Strictly validate `aud == self_resource_uri` on every incoming request | Resource Server | Cross-service token replay and confused-deputy token passthrough |
