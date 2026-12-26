# Research Supplement: OAuth 2.0 Security Best Current Practice (`RFC 9700` / `BCP 240`)

- **Batch**: `21513-b96` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E124`-`E126`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 9700: Best Current Practice for OAuth 2.0 Security (BCP 240)](https://www.rfc-editor.org/info/rfc9700/) (January 2025, Lodderstedt, Bradley, Labunets, & Fett), alongside the [OAuth.net RFC 9700 overview](https://oauth.net/2/oauth-best-practice/) and the active follow-on draft [Updates to OAuth 2.0 Security Best Current Practice](https://datatracker.ietf.org/doc/draft-ietf-oauth-security-topics-update/). RFC 9700 updates and extends RFCs 6749, 6750, and 6819 to consolidate modern OAuth 2.0 security requirements and deprecate unsafe legacy modes.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Exact Redirection URI Matching (Section 4.1)

RFC 9700 warns against allowing clients to register wildcard or pattern-based redirection URIs (such as `https://*.somesite.example/*`). Insufficient redirection URI validation enables attackers to:

- Redirect the user agent directly to an attacker-controlled URI to steal authorization codes or tokens.
- Chain an **open redirector** on the client domain with how browsers preserve URL fragments (`#access_token=...`) across HTTP 303 redirects, leaking front-channel tokens to an attacker domain (Section 4.1.2).
- Bind the exact `redirect_uri` used in the authorization request to the issued authorization code and verify it on token exchange; merely checking that the token-endpoint `redirect_uri` matches _some_ registered URI fails to catch tampering. When request origin and integrity are cryptographically verified (e.g., via JAR RFC 9101 or PAR RFC 9126 with client authentication), the authorization server may rely on that integrity check.

### 2.2 Deprecation of the Implicit Grant & Universal PKCE

- **Implicit Grant Deprecation**: Returning access tokens directly in the front-channel URL fragment (`response_type=token`) exposes tokens to browser history, proxy/OS logs, `Referer` headers, and open-redirector fragment forwarding (Section 4.1.2). Clients must use the Authorization Code grant instead.
- **Universal PKCE**: RFC 9700 recommends using PKCE (RFC 7636) across OAuth 2.0 clients to bind authorization codes to the initiating client instance and mitigate code interception and injection attacks.

### 2.3 Referer Leakage & Authorization Server Mix-Up Defenses

- **Referer Leakage**: If an attacker learns an authorization code or access token via a `Referer` header, they can replay or exfiltrate authorization; learning `state` also defeats `state`-based CSRF protection (RFC 6819 Section 4.4.1.8).
- **Mix-Up Attacks**: When a client interacts with multiple authorization servers using a shared redirection URI and stores the user's chosen server in a browser-bound session, an attacker who swaps the honest AS (`H-AS`) for an attacker AS (`A-AS`) can capture authorization codes or implicit access tokens. Defenses include per-issuer distinct redirect URIs or issuer identification (`iss` parameter, RFC 9207).

## 3. Architecture & Security Guardrails

| Hazard                                         | Root Cause                                                                              | Guardrail                                                                                                        |
| ---------------------------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Token or code theft via wildcard redirect URIs | Pattern-matched `redirect_uri` combined with an open redirector on the client           | Enforce exact string comparison for registered `redirect_uri` values and bind the request URI to the issued code |
| Front-channel access token leakage             | Use of legacy Implicit grant (`response_type=token`) returning tokens in URL fragments  | Disable Implicit grant; require Authorization Code + PKCE (`S256`) for all browser and native clients            |
| Multi-AS mix-up code exfiltration              | Single callback URL shared across multiple authorization servers without issuer binding | Require RFC 9207 `iss` verification or distinct per-AS redirection endpoints                                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 9700 (BCP 240): Best Current Practice for OAuth 2.0 Security](https://www.rfc-editor.org/info/rfc9700/)
- [OAuth 2.0 Security Best Current Practice -- OAuth.net](https://oauth.net/2/oauth-best-practice/)
- [Updates to OAuth 2.0 Security Best Current Practice (Internet-Draft) -- IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-oauth-security-topics-update/)
- Bind the exact `redirect_uri` used in the authorization request to the issued authorization code and verify it on token exchange; merely checking that the token-endpoint `redirect_uri` matches _some_ registered URI fails to catch tampering. When request origin and integrity are cryptographically verified (e.g., via JAR RFC 9101 or PAR RFC 9126 with client authentication), the authorization server may rely on that integrity check.
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Token or code theft via wildcard redirect URIs | Pattern-matched `redirect_uri` combined with an open redirector on the client | Enforce exact string comparison for registered `redirect_uri` values and bind the request URI to the issued code |
  | Front-channel access token leakage | Use of legacy Implicit grant (`response_type=token`) returning tokens in URL fragments | Disable Implicit grant; require Authorization Code + PKCE (`S256`) for all browser and native clients |
  | Multi-AS mix-up code exfiltration | Single callback URL shared across multiple authorization servers without issuer binding | Require RFC 9207 `iss` verification or distinct per-AS redirection endpoints |
