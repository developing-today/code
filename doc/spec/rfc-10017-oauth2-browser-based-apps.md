# RFC 10017: OAuth 2.0 for Browser-Based Applications (BCP 212)

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10017/
- **RFC Number**: 10017 (BCP 212)
- **Category**: Best Current Practice (IETF Stream)
- **Working Group / Area**: OAUTH (Web Authorization Protocol) / SEC (Security)
- **Publication Date**: August 2026
- **DOI**: 10.17487/RFC10017
- **Authors**: A. Parecki (Okta), P. De Ryck (Pragmatic Web Security), D. Waite (Ping Identity)
- **Builds On**: RFC 9700 (OAuth 2.0 Security BCP), RFC 8252 (BCP 212 Native Apps), RFC 6749, RFC 7636 (PKCE), RFC 9449 (DPoP)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Threat Model: Malicious JavaScript / WASM (Section 5)

Any malicious code running in a browser-based application's origin (via XSS
or compromised third-party scripts) executes with the same privileges as the
legitimate frontend. RFC 10017 classifies four concrete attack scenarios and
three consequences (in decreasing severity):

- **Attack Scenarios**:
  1. **Single-Execution Token Theft** (Sec 5.1.1): One-time exfiltration of
     current tokens from browser storage.
  2. **Persistent Token Theft** (Sec 5.1.2): Periodic polling to capture
     rotated tokens, defeating short lifetimes and refresh-token rotation.
  3. **Acquisition and Extraction of New Tokens** (Sec 5.1.3): Injecting a
     hidden iframe to run a silent Authorization Code flow against the user's
     existing AS session and minting fresh independent tokens (defeats storage
     isolation and DPoP because the attacker binds their own key pair).
  4. **Proxying Requests via the User's Browser** (Sec 5.1.4): Issuing
     authenticated requests directly from the compromised origin (inherent to
     all web apps; leads to Client Hijacking).
- **Consequences**: (1) Exploiting stolen refresh tokens, (2) exploiting stolen
  access tokens, (3) client hijacking (bounded by CORS/origin policies).

## 2. Recommended Architecture Patterns (Section 6, Decreasing Security Order)

| Pattern                                  | OAuth Client Type   | Token Exposure to Browser                           | Mitigated Attacks                                         | Recommended Use                                                       |
| ---------------------------------------- | ------------------- | --------------------------------------------------- | --------------------------------------------------------- | --------------------------------------------------------------------- |
| **Backend for Frontend (BFF)** (Sec 6.1) | Confidential client | None (cookie-based session only)                    | Scenarios 1, 2, 3 (no token theft or silent flow minting) | Strongly recommended for business, sensitive, and personal-data apps. |
| **Token-Mediating Backend** (Sec 6.2)    | Confidential client | Access token only (refresh token stays server-side) | Refresh token theft & silent flow minting                 | Use only when proxying API traffic through a BFF is infeasible.       |
| **Browser-Based OAuth Client** (Sec 6.3) | Public client       | Access token (and optional refresh token)           | None against same-origin XSS without extra isolation      | Not recommended for business, sensitive, or personal-data apps.       |

### 2.1 BFF Security Requirements (Section 6.1.3)

- **Confidential Client + Auth Code**: MUST act as a confidential client using
  Authorization Code grant (RFC 9700 Sec 2.1.1).
- **Cookie Security**: MUST set `Secure` and `HttpOnly`; SHOULD set
  `SameSite=Strict`, `Path=/`, omit `Domain`, and use `__Host-Http-` prefix;
  SHOULD encrypt client-side session cookies containing tokens.
- **CSRF Defense**: MUST implement CSRF protection (`SameSite=Strict` alone is
  insufficient if sibling subdomains exist on the same eTLD+1; SHOULD require
  a static custom request header to force CORS preflight, or use anti-forgery
  double-submit cookies).
- **Proxy Allowlist**: MUST enforce strict outbound destination host/path
  allowlists and per-endpoint HTTP method restrictions to prevent SSRF/token
  leakage.

### 2.2 Token-Mediating Backend Requirements (Section 6.2)

- MUST act as a confidential client with Authorization Code grant, apply BFF
  cookie security, and enforce CSRF protection on token-issuing endpoints.
- SHOULD NOT return a cached access token with a superset of requested scopes;
  instead downscope via refresh token or Resource Indicators (RFC 8707).

### 2.3 Browser-Based OAuth Public Client Requirements (Section 6.3)

- **PKCE**: Public clients MUST implement PKCE (RFC 7636) and authorization
  servers MUST support and enforce PKCE.
- **Exact Redirect URI**: Clients MUST register and use exact absolute HTTPS
  redirect URIs (no wildcards); AS MUST enforce exact matching.
- **No Static Secrets**: AS MUST NOT require statically embedded shared
  secrets for SPA client authentication.
- **Refresh Tokens** (Sec 6.3.2.3): If issued, AS MUST rotate on each use OR
  use sender-constrained tokens (e.g., DPoP RFC 9449), MUST enforce a max or
  inactivity expiration, and MUST NOT extend lifetime past the initial refresh
  token expiration; SHOULD tie lifetime to the AS user session.
- **In-Browser Messaging**: `postMessage` flows MUST verify both initiator and
  receiver origins.

## 3. Discouraged and Deprecated Patterns (Section 7)

- **Implicit Grant** (Sec 7.2): AS MUST NOT issue access tokens in the
  authorization response; clients MUST NOT use Implicit grant (leaks via URL
  fragment, browser history sync, and third-party scripts).
- **Resource Owner Password Credentials (ROPC)** (Sec 7.3): MUST NOT be used.
- **Service Worker OAuth Flow** (Sec 7.4): Not recommended; malicious JS can
  unregister the Service Worker and launch a silent flow in a new frame.
- **Single-Domain Apps Without OAuth** (Sec 7.1): Simple same-domain web apps
  often need only OpenID Connect login + secure HttpOnly session cookies.

## 4. Browser Token Storage & Hardening (Sections 8-9)

- **JavaScript Cookies**: NOT RECOMMENDED for storing tokens (auto-attached to
  same-domain requests).
- **Service Worker / Web Worker**: Can isolate refresh tokens from the main
  window (never persist in shared `IndexedDB`), but cannot block Scenario 3.
- **In-Memory / Closures**: Vulnerable to prototype poisoning in complex
  browser runtimes.
- **`localStorage` / `sessionStorage` / `IndexedDB`**: Accessible to same-origin
  XSS and not guaranteed encrypted at rest on disk (even WebCrypto
  non-extractable keys lack OS/TPM storage guarantees).
- **Defense in Depth**: Minimize access-token lifetimes/scopes (RFC 8707),
  use DPoP (RFC 9449) where applicable, mitigate AS mix-up (RFC 9700 Sec 4.4),
  and isolate one application per `<scheme, hostname, port>` origin.
- **IANA Considerations**: None (no IANA actions).
