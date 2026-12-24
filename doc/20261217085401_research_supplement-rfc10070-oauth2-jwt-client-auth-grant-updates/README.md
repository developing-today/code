# RFC 10070: Updates to OAuth 2.0 JWT Client Authentication and Assertion-Based Authorization Grants

- **Batch**: `21513-b291` (`Track B`, cells `B385`-`B387`)
- **References**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://www.rfc-editor.org/info/rfc10070/ (RFC 10070, M. B. Jones, B. Campbell, C. Mortimore, F. Skokan, November 2026)
  - https://datatracker.ietf.org/doc/html/draft-ietf-oauth-rfc7523bis-11

## 1. Scope and Problem Statement

RFC 10070 (published November 2026) updates RFC 7521 (Assertion Framework), RFC 7522 (SAML 2.0 Profile), RFC 7523 (JWT Profile), and RFC 9126 (Pushed Authorization Requests / PAR) to close an audience-ambiguity vulnerability in OAuth 2.0 assertion-based client authentication.

Previously, RFC 7523 and RFC 9126 allowed clients to place either an authorization server's token endpoint URL, another endpoint URL (such as PAR), or an issuer identifier in the JWT `aud` claim, and permitted multi-valued `aud` arrays. Because RFC 8414 Section 3.3 only requires clients to validate the returned `issuer` metadata value against the expected issuer -- not individual endpoint URLs -- accepting endpoint URLs or multi-valued audiences opened cross-endpoint and cross-server audience-injection and replay vectors (documented in the `private_key_jwt` disclosure and University of Stuttgart audience-injection analyses).

## 2. Normative Audience (`aud`) Rules

RFC 10070 splits assertion audience validation cleanly into two paths:

1. **Client Authentication (`private_key_jwt`, symmetric JWT client auth, and PAR / RFC 9126)**:
   - The `aud` claim MUST contain the authorization server's **issuer identifier URL** (as defined in RFC 8414) as its **sole** value.
   - The authorization server MUST have an issuer identifier to use this profile.
   - The token endpoint URL (or PAR / introspection / revocation endpoint URLs) MUST NOT be used as an audience value.
   - Multi-valued `aud` arrays are forbidden; the authorization server MUST reject any client-authentication JWT that does not contain its own issuer identifier as its sole audience value (a single-element array containing only the issuer identifier is permitted by RFC 10070, though stricter profiles such as FAPI 2.0 require a bare JSON string).
   - Because the issuer identifier is now unambiguous, out-of-band bilateral agreement on custom audience identifiers in RFC 7523 Section 5 is no longer needed for client-authentication JWTs.
2. **Assertion-Based Authorization Grants (`urn:ietf:params:oauth:grant-type:jwt-bearer`)**:
   - To avoid unnecessary breakage in deployed enterprise grant flows, RFC 10070 does NOT mandate issuer-only `aud` for JWT bearer authorization grants.
   - The client remains responsible for ensuring the grant assertion's `aud` is appropriate for the target authorization server, which MAY still be identified by either its issuer identifier or its token endpoint URL.
3. **SAML 2.0 Client Authentication (RFC 7522)**:
   - RFC 10070 deprecates the use of SAML 2.0 assertions for OAuth 2.0 client authentication while tightening RFC 7521 assertion audience language toward the authorization server's issuer identifier.

## 3. Explicit Typing (`typ: client-authentication+jwt`)

Following RFC 8725 (JWT Best Current Practices), RFC 10070 registers the explicit media type subtype `client-authentication+jwt` (encoding: binary JWT base64url segments separated by `.`, no required or optional parameters):

- **Client Guidance**: Clients SHOULD set the JWS/JWE `typ` header parameter to `client-authentication+jwt` to prevent cross-JWT confusion (for example, distinguishing client-authentication assertions from RFC 9101 JAR request objects or ID tokens).
- **Server Transition Asymmetry**: RFC 10070 intentionally keeps `typ` as `SHOULD` rather than `MUST` so authorization servers can enforce the tightened issuer-only `aud` requirement without breaking clients that already send issuer-only `aud` but have not yet adopted explicit typing.

## 4. Rollout and Conformance Checklist

- **Client-First Migration**: Update OAuth 2.0 clients first to emit `aud = <issuer>` (exact match to `/.well-known/oauth-authorization-server` or `/.well-known/openid-configuration` `issuer`, as a JSON string for FAPI 2.0 compatibility) and `typ = "client-authentication+jwt"` on both token and PAR requests.
- **Server Enforcement**: Reject multi-valued `aud` arrays and endpoint-URL audiences on client authentication (`private_key_jwt` and PAR), while keeping the JWT bearer authorization grant validator separate so grant flows accepting issuer or token endpoint URLs do not conflate with client auth.
- **Cross-JWT Confusion Hygiene**: Combine `typ: client-authentication+jwt` with RFC 9101 Section 10.8 guidance (avoid setting `sub = client_id` in JAR request objects) so request objects cannot be replayed as client-authentication assertions.
