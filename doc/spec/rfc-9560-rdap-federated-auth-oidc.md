# RFC 9560: Federated Authentication for the Registration Data Access Protocol (RDAP) Using OpenID Connect

## Metadata

- **RFC**: 9560
- **Title**: Federated Authentication for the Registration Data Access Protocol (RDAP) Using OpenID Connect
- **Published**: April 2024
- **Status**: Proposed Standard (IETF REGEXT Working Group, OPS Area)
- **Author**: S. Hollenbeck
- **DOI**: `10.17487/RFC9560`
- **Source**: https://www.rfc-editor.org/info/rfc9560/

## 1. Scope and Client Models (Sections 1, 3)

RFC 9560 specifies a federated authentication system for the Registration Data Access Protocol (RDAP, RFC 7480/7481/9082/9083) built on OpenID Connect 1.0 (OIDC) and OAuth 2.0 (RFC 6749). Instead of maintaining per-registry credentials, RDAP servers outsource authentication to OpenID Providers (OPs) and evaluate returned identity claims against local access control policies. All RDAP requests described in RFC 9560 use HTTP `GET` (RFC 9110).

### 1.1 Client Types (Section 3.1.2)

- **Session-Oriented Clients**: Delegate OIDC authentication to the RDAP server (which acts as the OIDC Relying Party, RP) and maintain session state via HTTP cookies (RFC 6265).
- **Token-Oriented Clients**: Act directly as the OIDC RP with the OP and send Bearer access tokens (`Authorization: Bearer ...`, RFC 6750) to the RDAP server (which acts as an OAuth 2.0 Resource Server and validates tokens via introspection RFC 7662 or JWT inspection RFC 9068). Support for token-oriented clients requires a default OP.
- **Consistency Rule**: Clients MUST NOT mix session-oriented and token-oriented requests while interacting with an OP. Servers SHOULD support both client types and MUST set at least one of `sessionClientSupported` or `tokenClientSupported` to `true`.

### 1.2 Specialized RDAP OIDC Scope and Claims (Section 3.1.5)

RDAP-specific claims are requested via OAuth scope `"rdap"`:

- `rdap_allowed_purposes`: Optional array of case-sensitive `StringOrURI` purpose values (RFC 7519) assigned by the OP. Unrecognized values MUST be ignored.
- `rdap_dnt_allowed`: Optional JSON boolean literal authorizing "do not track" queries. When `true` and permitted by local regulations, servers MUST NOT log, track, or record any association between the query and the end-user identity.

## 2. Common Protocol Features (Sections 4, 8)

- **Conformance Identifier**: Responses using this extension MUST include `"farv1"` in `rdapConformance` (RFC 9083).
- **`farv1_openidcConfiguration` (Section 4.1)**: Returned in RDAP `help` responses with required booleans `sessionClientSupported`, `tokenClientSupported`, `dntSupported`, optional booleans `providerDiscoverySupported` (default `true`), `issuerIdentifierSupported` (default `true`), `implicitTokenRefreshSupported` (default `false`), and optional `openidcProviders` array (`iss`, `name`, optional `default` with at most one `true`, optional `additionalAuthorizationQueryParams`).
- **Common Query Parameters (Section 4.2)**:
  - `farv1_qp`: Declares a single query purpose; server MUST return HTTP `403 Forbidden` if not in `rdap_allowed_purposes`.
  - `farv1_dnt`: Boolean (`true`/`false`) requesting no identity logging; server MUST return HTTP `403 Forbidden` if unable to honor it.
  - Unrecognized query parameters MUST be ignored; identification tied to an unsupported OP MUST return HTTP `400 Bad Request`.

## 3. Session-Oriented and Token-Oriented Flows (Sections 5, 6)

### 3.1 Session-Oriented Path Segments and Data Structures (Section 5)

- **Data Structures**: `farv1_session` (`userID`, `iss`, `userClaims`, `sessionInfo: { tokenExpiration, tokenRefresh }`) and `farv1_deviceInfo` (OAuth 2.0 Device Authorization Grant, RFC 8628: `device_code`, `user_code`, `verification_uri`, `verification_uri_complete`, `expires_in`, `interval`).
- **Path Segments**:
  - `farv1_session/login`: Starts a session and sets an HTTP cookie. Accepts `farv1_id` (query param or HTTP Basic header with no password, RFC 7617) or `farv1_iss`. A login request carrying an existing session cookie MUST return HTTP `409 Conflict`.
  - `farv1_session/device` and `farv1_session/devicepoll`: UI-constrained login using RFC 8628; `devicepoll` MUST include `farv1_dc=<device_code>`.
  - `farv1_session/status`: Returns active `farv1_session` or omits it if no active session.
  - `farv1_session/refresh`: Refreshes session/access token; if `implicitTokenRefreshSupported` is `true`, the server refreshes on expired queries and returns HTTP `401 Unauthorized` on refresh failure.
  - `farv1_session/logout`: Invalidates the HTTP cookie and SHOULD revoke tokens (RFC 7009) or invoke OIDC RP-Initiated Logout if supported by the OP.
- **Sequencing Errors**: Sending `status`, `refresh`, or `logout` without a session cookie MUST return HTTP `409 Conflict`; expired or logged-out cookies MUST return HTTP `401 Unauthorized`.

### 3.2 Token-Oriented Processing (Section 6)

- Token-oriented clients MUST pass `farv1_iss` on RDAP queries when the access token was issued by a remote OP.
- Servers MUST validate bearer tokens before access control (via RFC 7662 introspection or JWT validation) and MAY cache validated claims until expiration.
- When an `aud` claim does not match the RP's `client_id` (e.g., proxy scenarios), the RP can use OAuth 2.0 Token Exchange (RFC 8693).

## 4. Security and IANA Considerations (Sections 9, 10)

- **Security (Section 10)**: TLS usage MUST follow RFC 9325. The OAuth 2.0 Implicit Flow is insecure and MUST NOT be used; Authorization Code Flow (`response_type=code`) is assumed. `userClaims` may contain PII and requires disclosure controls; `rdap_dnt_allowed` relies on out-of-band trust and can impact auditability.
- **IANA Registries (Section 9)**:
  - Registers `farv1` in the "RDAP Extensions" registry.
  - Registers `rdap_allowed_purposes` and `rdap_dnt_allowed` in the "JSON Web Token Claims" registry.
  - Creates the "Registration Data Access Protocol (RDAP) Query Purpose Values" registry (Specification Required, RFC 8126; ASCII `[A-Za-z_]` length 1-64) seeded with 11 ICANN EWG purpose values (`domainNameControl`, `personalDataProtection`, `technicalIssueResolution`, `domainNameCertification`, `individualInternetUse`, `businessDomainNamePurchaseOrSale`, `academicPublicInterestDNSResearch`, `legalActions`, `regulatoryAndContractEnforcement`, `criminalInvestigationAndDNSAbuseMitigation`, `dnsTransparency`).
