# Research Supplement: RFC 8414 & RFC 9728 OAuth 2.0 Metadata Discovery

- **Batch**: `21513-b91` (`code-producer-seat`)
- **Track / Cells**: Track E (`E118`-`E120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes OAuth 2.0 metadata discovery across [How RFC 8414 OAuth 2.0 Authorization Server Metadata Works -- Duende Software](https://duendesoftware.com/rfc/how-rfc-8414-oauth-2-0-authorization-server-metadata-works) and [RFC 9728: OAuth 2.0 Protected Resource Metadata](https://www.rfc-editor.org/rfc/rfc9728?utm_source=webpixie.io). It highlights the critical URL-construction difference between RFC 8414 and OpenID Connect Discovery for path-based issuers, mandatory `issuer` verification against mix-up attacks, and how RFC 9728 advertises trusted authorization servers for a protected resource.

## 2. Primary Specification & Grounded Mechanics

### 2.1 RFC 8414 Authorization Server Metadata & Path Insertion

RFC 8414 defines `/.well-known/oauth-authorization-server` so OAuth 2.0 clients can dynamically discover authorization endpoints, token endpoints, `jwks_uri`, supported grant types, PKCE methods, and signing algorithms.

- **Path-Based Issuer Difference (RFC 8414 vs OIDC Discovery)**: When an issuer identifier contains a path component (for example, `https://example.com/tenant1`):
  - **RFC 8414** inserts `.well-known/oauth-authorization-server` **between** the host and the path: `https://example.com/.well-known/oauth-authorization-server/tenant1`.
  - **OpenID Connect Discovery** appends `/.well-known/openid-configuration` **after** the issuer path: `https://example.com/tenant1/.well-known/openid-configuration`.
- **Mandatory Issuer Match**: After fetching the metadata JSON document, clients **MUST** verify that the `issuer` member inside the document matches the exact issuer identifier used to construct the metadata URL. Skipping this check enables authorization-server mix-up attacks where a malicious or misconfigured endpoint redirects tokens to the wrong authority.

### 2.2 RFC 9728 Protected Resource Metadata

RFC 9728 introduces `/.well-known/oauth-protected-resource` so resource servers (APIs) can publish machine-readable metadata about themselves:

- **Authorization Server Advertisement**: A protected resource's metadata document advertises which authorization servers are valid for issuing access tokens accepted by that resource, removing brittle out-of-band client configuration.
- **Bidirectional Discovery (`protected_resources`)**: RFC 9728 also registers the `protected_resources` metadata field in RFC 8414 authorization server metadata so clients and tooling can correlate authorization servers with the protected resources they serve.

## 3. Security & Integration Guardrails

| Hazard                                              | Root Cause                                                                     | Guardrail                                                                                                |
| --------------------------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------- |
| `404` on multi-tenant discovery                     | Client appends `/.well-known/oauth-authorization-server` after the tenant path | Insert `.well-known/oauth-authorization-server` between host and path per RFC 8414                       |
| Issuer mix-up / confused-deputy token theft         | Client trusts fetched metadata without validating the `issuer` field           | Strictly require `metadata.issuer == expected_issuer` before using any discovered endpoint or `jwks_uri` |
| Unbounded dynamic discovery (SSRF)                  | Client blindly fetches arbitrary `.well-known` URLs from untrusted headers     | Enforce HTTPS, allowlists or trust roots, and private-IP egress blocks on metadata fetches               |
| Hardcoded AS-to-API mappings drifting in production | Clients cache static authorization server URLs per API                         | Adopt RFC 9728 `/.well-known/oauth-protected-resource` discovery with bounded cache TTLs                 |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9728: OAuth 2.0 Protected Resource Metadata](https://www.rfc-editor.org/rfc/rfc9728?utm_source=webpixie.io)
- [How RFC 8414 OAuth 2.0 Authorization Server Metadata Works -- Duende Software](https://duendesoftware.com/rfc/how-rfc-8414-oauth-2-0-authorization-server-metadata-works)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | `404` on multi-tenant discovery | Client appends `/.well-known/oauth-authorization-server` after the tenant path | Insert `.well-known/oauth-authorization-server` between host and path per RFC 8414 |
  | Issuer mix-up / confused-deputy token theft | Client trusts fetched metadata without validating the `issuer` field | Strictly require `metadata.issuer == expected_issuer` before using any discovered endpoint or `jwks_uri` |
  | Unbounded dynamic discovery (SSRF) | Client blindly fetches arbitrary `.well-known` URLs from untrusted headers | Enforce HTTPS, allowlists or trust roots, and private-IP egress blocks on metadata fetches |
  | Hardcoded AS-to-API mappings drifting in production | Clients cache static authorization server URLs per API | Adopt RFC 9728 `/.well-known/oauth-protected-resource` discovery with bounded cache TTLs |
