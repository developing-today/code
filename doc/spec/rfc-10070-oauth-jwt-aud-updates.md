# RFC 10070: Updates to OAuth 2.0 JWT Client Authentication and Assertion-Based Authorization Grants

- **Source**: [RFC 10070](https://www.rfc-editor.org/info/rfc10070/) (DOI: `https://doi.org/10.17487/RFC10070`)
- **Status**: Proposed Standard (IETF OAUTH Working Group, Security Area)
- **Published**: November 2026
- **Authors**: M. B. Jones, B. Campbell, C. Mortimore, F. Skokan
- **Updates**: RFC 7521, RFC 7522, RFC 7523, RFC 9126
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Security Motivation (Audience Injection Mitigation)

Security analysis of OpenID Federation and OAuth 2.0 `private_key_jwt` (Hosseyni, Kuesters, Wuertele; January 2025 disclosure / IACR ePrint 2025/629) showed that permitting multiple interchangeable audience values (such as token endpoint URLs, PAR endpoint URLs, or arbitrary strings) in client authentication assertions enables **audience injection attacks** across endpoints because clients validate the authorization server's issuer identifier (RFC 8414 Section 3.3) but cannot directly validate other metadata endpoint URLs.

RFC 10070 eliminates audience ambiguity by mandating that JWT client authentication assertions use **only the authorization server's issuer identifier URL (RFC 8414)** as their sole `aud` claim value, introducing explicit JWT typing (`client-authentication+jwt`), and deprecating SAML Bearer Assertions for client authentication.

## 2. Normative Updates by RFC

### 2.1 Updates to RFC 7521 (Assertion Framework)

- Replaces Section 5.1 `Audience` definition: identifies the single intended party; the authorization server's **issuer identifier** (RFC 8414) can be used instead of the token endpoint URL.

### 2.2 Updates to RFC 7522 (SAML 2.0 Profile)

- **Section 2.2 (Client Authentication Deprecated)**: SAML Bearer Assertions (`urn:ietf:params:oauth:client-assertion-type:saml2-bearer`) **MUST NOT** be used for client authentication in any new applications. Existing deployments may migrate away or tighten audience validation in parallel with RFC 7523 updates.
- **Section 3 Item 2 (Authorization Grants)**: `<Audience>` inside `<AudienceRestriction>` MAY be the authorization server's issuer identifier, token endpoint URL, or SAML Entity ID; the client is responsible for appropriateness, and the authorization server MUST reject assertions lacking its own identity.

### 2.3 Updates to RFC 7523 (JWT Profile)

- **Section 3 Item 3 (Differentiated `aud` Rules)**:
  1. **Authorization Grants**: Client ensures `aud` is appropriate; authorization server MAY be identified by either its issuer identifier or token endpoint URL.
  2. **Client Authentication (`private_key_jwt`, `client_secret_jwt`)**:
     - The authorization server MUST have an RFC 8414 issuer identifier.
     - The `aud` claim **MUST** contain the authorization server's **issuer identifier as its sole value**.
     - The token endpoint URL **MUST NOT** be used as an audience value.
     - The authorization server **MUST reject** any client authentication JWT whose `aud` claim does not contain its issuer identifier as the sole value.
     - Audience comparison uses RFC 3986 Section 6.2.1 Simple String Comparison unless profiled otherwise.
- **Section 3.2 (Explicit Typing)**:
  - Client authentication JWTs **SHOULD** set JOSE header `"typ": "client-authentication+jwt"` (or a more specific profile type).
  - Servers are **NOT RECOMMENDED** to reject JWTs lacking explicit `typ` values, because tightened `aud` enforcement provides the primary security protection and rejecting untyped tokens would break already-compliant clients during rollout.
- **Section 5**: Out-of-band agreement on custom "audience identifiers" is no longer required for client authentication JWTs.

### 2.4 Updates to RFC 9126 (Pushed Authorization Requests)

- Replaces the final paragraph of Section 2: for JWT client assertion-based authentication (`private_key_jwt` / `client_secret_jwt`) at the PAR endpoint, the authorization server's RFC 8414 issuer identifier URL **MUST** be used as the sole `aud` value, and the server **MUST reject** any JWT not meeting this rule (reversing the prior RFC 9126 requirement to accept token or PAR endpoint URLs).
- Applies the same `"typ": "client-authentication+jwt"` SHOULD recommendation and NOT RECOMMENDED server-rejection guidance.

## 3. IANA Registrations and Updates

- **New Media Type**: `application/client-authentication+jwt` (Common usage, binary encoding as period-separated base64url segments, change controller IETF, reference Section 4 of RFC 10070).
- **Updated OAuth Token Endpoint Authentication Methods**: added RFC 10070 reference to `private_key_jwt` and `client_secret_jwt`.
- **Updated OAuth URI Registry Entries**: added RFC 10070 reference to:
  - `urn:ietf:params:oauth:grant-type:jwt-bearer`
  - `urn:ietf:params:oauth:client-assertion-type:jwt-bearer`
  - `urn:ietf:params:oauth:grant-type:saml2-bearer`
  - `urn:ietf:params:oauth:client-assertion-type:saml2-bearer`

## 4. Rollout and Interoperability Considerations

Compatibility is **asymmetric**:

- Updated clients (emitting sole issuer identifier `aud` and `"typ": "client-authentication+jwt"`) interoperate with both updated and legacy authorization servers.
- Legacy clients (emitting token or PAR endpoint URLs in `aud`, or multi-valued `aud` arrays) will fail against authorization servers enforcing RFC 10070.
- Operators SHOULD upgrade clients before -- or in coordination with -- enabling strict sole-issuer `aud` enforcement on authorization servers.
