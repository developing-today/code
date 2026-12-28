# Research Supplement: OAuth 2.1, PKCE, and DPoP Sender-Constrained Tokens (Track E: E40-E42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E40 OAuth 2.1 and PKCE RFC 7636 eliminating implicit and password grants for public web and CLI clients, E41 DPoP RFC 9449 sender-constrained access and refresh tokens blocking bearer-token replay, E42 refresh-token rotation with reuse detection and mapping OIDC federation onto ID capabilities)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

When ID integrates with external identity providers (OIDC/OAuth) for enterprise SSO, hosted gateways, or third-party integrations, classic bearer-token OAuth flows suffer from authorization-code interception and stolen-token replay across hosts:

1. Why do OAuth 2.1 and RFC 9700 mandate PKCE for all authorization-code flows and drop the legacy implicit and resource-owner-password grants?
2. How does DPoP (RFC 9449) cryptographically bind access and refresh tokens to a client's local asymmetric key pair without requiring client-side mTLS certificates?
3. How should external OIDC identity assertions be bridged into ID's internal capability layer without leaking coarse global scopes?

## 2. Primary Source Findings

### 2.1 OAuth 2.1, RFC 9700, and Mandatory PKCE (E40)

RFC 9700 (OAuth 2.0 Security Best Current Practice) and the OAuth 2.1 consolidation draft remove the Implicit grant (`response_type=token`) and Resource Owner Password Credentials grant, enforce exact redirect-URI matching, and require PKCE (`code_challenge` / `code_verifier`, RFC 7636) across all clients -- including confidential servers -- to defeat authorization-code interception and injection attacks (see [RFC 7636: Proof Key for Code Exchange (PKCE)](https://datatracker.ietf.org/doc/html/rfc7636), [RFC 9700: Best Current Practice for OAuth 2.0 Security](https://datatracker.ietf.org/doc/html/rfc9700), and [OAuth 2.1 Authorization Framework Draft](https://datatracker.ietf.org/doc/draft-ietf-oauth-v2-1/)).

- **CLI and native app hygiene**: Native and CLI clients must use the system browser with a loopback redirect (`http://127.0.0.1:<ephemeral_port>`) and PKCE S256 rather than embedding WebViews or prompting for raw passwords.

### 2.2 DPoP Sender-Constrained Tokens (RFC 9449) (E41)

Standard `Authorization: Bearer <token>` credentials grant full authority to anyone who exfiltrates the token string from logs, browser storage, or proxies. Demonstrating Proof of Possession (DPoP, RFC 9449) binds an access or refresh token (`cnf.jkt` thumbprint claim) to a client-generated asymmetric key pair (e.g., WebCrypto non-extractable `ES256` key in IndexedDB, or local OS keychain key for CLIs) (see [RFC 9449: OAuth 2.0 Demonstrating Proof of Possession (DPoP)](https://datatracker.ietf.org/doc/html/rfc9449)).

- **Per-request proof**: Every API call sends a short-lived signed `DPoP` JWT containing the HTTP method (`htm`), target URI (`htu`), access-token hash (`ath`), and server-issued nonce (`nonce`). A stolen token cannot be replayed from another device without the non-extractable private key.

### 2.3 Refresh-Token Reuse Detection and OIDC-to-Capability Bridging (E42)

OpenID Connect (OIDC Core 1.0) adds a signed `id_token` JWT establishing user identity (`iss`, `sub`) on top of OAuth 2.0 (see [OpenID Connect Core 1.0 Specification](https://openid.net/specs/openid-connect-core-1_0.html)).

- **Rotation + reuse detection**: For public clients without DPoP, rotating refresh tokens on every use and revoking the entire token family immediately if an already-spent refresh token is presented turns silent token theft into a detectable, self-revoking event.
- **Narrow capability minting**: Treat an OIDC `id_token` strictly as a login/authentication boundary; exchange it once at the ID gateway for narrowly scoped, short-lived, sender-constrained ID capabilities rather than forwarding raw OIDC bearer tokens across internal services.

## 3. Design Implications for ID

| Auth Boundary           | Recommended Default for ID                                                                                | Trade-Off / Guardrail                                                               |
| :---------------------- | :-------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- |
| Public web / CLI login  | Authorization Code + PKCE (`S256`) via system browser / loopback                                          | Never support Implicit or Password grants; enforce exact redirect URIs              |
| Token replay protection | Support DPoP (`RFC 9449`) with non-extractable WebCrypto / keychain keys                                  | Fall back to short-lived tokens + refresh-token reuse detection when IdP lacks DPoP |
| OIDC federation         | Map `(iss, sub)` at login to ID principal; mint narrow ID capabilities                                    | Never authorize internal resource operations solely on coarse OIDC scopes           |
| Storage hygiene         | Avoid storing bearer tokens in `localStorage`; prefer BFF HttpOnly cookies or DPoP + non-extractable keys | Reduces blast radius of any XSS bug                                                 |

## 4. Open Questions and Follow-Up Hooks

- Should ID's self-hosted web gateway implement a Backend-for-Frontend (BFF) session cookie boundary by default so browsers never hold raw OAuth refresh tokens directly?
- How should ID CLI's loopback OAuth login degrade cleanly over headless SSH sessions (e.g., RFC 8628 Device Authorization Grant)?

## 5. Primary Sources

1. [RFC 7636: Proof Key for Code Exchange (PKCE)](https://datatracker.ietf.org/doc/html/rfc7636)
2. [RFC 9449: OAuth 2.0 Demonstrating Proof of Possession (DPoP)](https://datatracker.ietf.org/doc/html/rfc9449)
3. [RFC 9700: Best Current Practice for OAuth 2.0 Security](https://datatracker.ietf.org/doc/html/rfc9700)
4. [OpenID Connect Core 1.0 Specification](https://openid.net/specs/openid-connect-core-1_0.html)
5. [IETF OAuth 2.1 Authorization Framework Draft](https://datatracker.ietf.org/doc/draft-ietf-oauth-v2-1/)
   | Auth Boundary | Recommended Default for ID | Trade-Off / Guardrail |
   | :--- | :--- | :--- |
   | Public web / CLI login | Authorization Code + PKCE (`S256`) via system browser / loopback | Never support Implicit or Password grants; enforce exact redirect URIs |
   | Token replay protection | Support DPoP (`RFC 9449`) with non-extractable WebCrypto / keychain keys | Fall back to short-lived tokens + refresh-token reuse detection when IdP lacks DPoP |
   | OIDC federation | Map `(iss, sub)` at login to ID principal; mint narrow ID capabilities | Never authorize internal resource operations solely on coarse OIDC scopes |
   | Storage hygiene | Avoid storing bearer tokens in `localStorage`; prefer BFF HttpOnly cookies or DPoP + non-extractable keys | Reduces blast radius of any XSS bug |
