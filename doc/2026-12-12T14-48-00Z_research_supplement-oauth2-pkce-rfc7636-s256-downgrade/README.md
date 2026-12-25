# Track E Supplement (E85-E87): OAuth 2.0 PKCE (RFC 7636) S256 & Downgrade Prevention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Application & Browser Security) -- `E85`, `E86`, `E87`
- **Created**: 2026-12-12T14:48:00Z

## 1. Scope & Motivation

Public OAuth 2.0 clients (native mobile apps, desktop CLI tools, and SPAs)
cannot keep a static client credential confidential, leaving them vulnerable to
authorization code interception (e.g., via custom URI scheme hijacking on mobile
OSes or browser history leakage). RFC 7636 -- Proof Key for Code Exchange
(PKCE) -- binds every authorization code to a fresh, per-request high-entropy
`code_verifier` held only by the legitimate client instance, and OAuth 2.0
Security Best Current Practice extends PKCE to confidential clients as well to
defeat code-injection attacks.

## 2. RFC 7636 `code_verifier` & `code_challenge` Mechanics (`E85`)

| Parameter                     | RFC 7636 Specification                                                                                                    | Validation Requirement                                                                                           |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **`code_verifier`**           | High-entropy random string, length **43 to 128** unreserved ASCII chars (`[A-Z] / [a-z] / [0-9] / "-" / "." / "_" / "~"`) | Generate 32 random octets from a CSPRNG and base64url-encode (no padding) to produce a 43-octet verifier         |
| **`code_challenge` (`S256`)** | `BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))`                                                                          | Mandatory To Implement (MTI) on authorization servers; clients MUST use `S256` whenever capable                  |
| **`code_challenge_method`**   | `"S256"` (recommended/mandatory) or `"plain"` (defaults to `"plain"` if omitted!)                                         | Authorization servers MUST reject `"plain"` for modern clients and require explicit `code_challenge_method=S256` |

Exchange flow:

1. Client sends `code_challenge` and `code_challenge_method=S256` in the
   Authorization Request.
2. Authorization server stores `(code_challenge, code_challenge_method)` bound
   to the issued authorization `code`.
3. Client sends raw `code_verifier` in the Token Request; the server recomputes
   `BASE64URL(SHA256(code_verifier))` and rejects the exchange on mismatch.

## 3. PKCE Downgrade & Code-Injection Threat Model (`E86`)

Per the IETF OAuth 2.0 Security Best Current Practice
(`draft-ietf-oauth-security-topics`), **optional PKCE enforcement is broken**:

- **The Downgrade Attack**: If an authorization server only checks PKCE when
  `code_challenge` is present in the authorization request (and allows non-PKCE
  flows when absent), an attacker can initiate an OAuth flow on their own
  device, strip `code_challenge` from the authorization request, obtain an
  unbound `code`, and inject that `code` into the victim's browser callback.
- **Why Token-Endpoint Validation Alone Fails**: When the victim's client
  redeems the attacker's unbound `code` and sends its own `code_verifier`, a
  lenient authorization server that ignores unexpected `code_verifier` values
  for non-PKCE codes completes the exchange -- logging the victim into the
  attacker's account (login CSRF).
- **Mandatory Server Defense**:
  1. Require `code_challenge` + `code_challenge_method=S256` for all public
     clients (and strongly enforce for confidential clients).
  2. **Reject** any token request that includes `code_verifier` when the
     associated authorization request did **not** include `code_challenge`.
  3. **Reject** any token request missing `code_verifier` when `code_challenge`
     was sent.

## 4. Client & Server Implementation Checklist (`E87`)

- **Always Send `code_challenge_method=S256` Explicitly**: Omitting
  `code_challenge_method` causes RFC 7636 servers to default to `"plain"`,
  exposing the verifier in the authorization URL/logs.
- **Pair PKCE with `state` or OIDC `nonce`**: Keep `state` validation (or
  strict AS-enforced PKCE + `nonce`) to protect against CSRF across all OAuth
  flows.
- **Single-Use Authorization Codes**: Immediately invalidate the authorization
  code and its bound `code_challenge` after the first redemption attempt.

## 5. Primary References

- IETF RFC 7636 -- Proof Key for Code Exchange by OAuth Public Clients:
  https://datatracker.ietf.org/doc/html/rfc7636
- IETF OAuth 2.0 Security Best Current Practice (PKCE Downgrade Analysis):
  https://datatracker.ietf.org/doc/html/draft-ietf-oauth-security-topics-22
  | Parameter | RFC 7636 Specification | Validation Requirement |
  | --- | --- | --- |
  | **`code_verifier`** | High-entropy random string, length **43 to 128** unreserved ASCII chars (`[A-Z] / [a-z] / [0-9] / "-" / "." / "_" / "~"`) | Generate 32 random octets from a CSPRNG and base64url-encode (no padding) to produce a 43-octet verifier |
  | **`code_challenge` (`S256`)** | `BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))` | Mandatory To Implement (MTI) on authorization servers; clients MUST use `S256` whenever capable |
  | **`code_challenge_method`** | `"S256"` (recommended/mandatory) or `"plain"` (defaults to `"plain"` if omitted!) | Authorization servers MUST reject `"plain"` for modern clients and require explicit `code_challenge_method=S256` |
