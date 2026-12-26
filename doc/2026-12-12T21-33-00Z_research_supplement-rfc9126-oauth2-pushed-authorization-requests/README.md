# Track E Supplement (E103-E105): RFC 9126 OAuth 2.0 Pushed Authorization Requests (PAR)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Identity, Auth & Access Control) -- `E103`, `E104`, `E105`
- **Created**: 2026-12-12T21:33:00Z

## 1. Scope & Motivation

In standard OAuth 2.0 authorization code flows, authorization parameters
(`scope`, `redirect_uri`, `claims`, PKCE `code_challenge`) travel through the
user-agent browser redirect URL. That exposes request parameters to tampering,
leaks sensitive claims into browser history or proxy logs, and hits URL length
limits on large requests. RFC 9126 (September 2021) defines **Pushed
Authorization Requests (PAR)**, moving authorization payloads to a direct,
authenticated back-channel `POST` and passing only an opaque, short-lived
`request_uri` through the browser.

## 2. Back-Channel Push Flow & Metadata (`E103`)

| Step / Field                                                          | Contract & Semantics                                                                                                                                                                                                                   |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **1. Back-Channel `POST` to `pushed_authorization_request_endpoint`** | Client authenticates using the same client authentication method as the token endpoint and submits standard authorization parameters (or a JAR RFC 9101 `request` JWT). Server MUST reject requests that already supply `request_uri`. |
| **2. PAR Response (`request_uri`, `expires_in`)**                     | Server returns a short-lived `request_uri` reference and `expires_in` lifetime in seconds (typically 5-600s). The server does not need to expose request contents to third parties at that URI.                                        |
| **3. Front-Channel Redirect**                                         | Client redirects the user-agent to the authorization endpoint with only `client_id` and `request_uri`, usable regardless of OIDC `require_request_uri_registration` metadata.                                                          |
| **Enforcement Metadata (`require_pushed_authorization_requests`)**    | Boolean discovery and client registration metadata (default `false`); when `true`, the authorization server rejects non-PAR front-channel authorization requests.                                                                      |

## 3. Security Mitigations & Threat Model (`E104`)

RFC 9126 Section 7 calls out five specific threat classes and required defenses:

- **Request URI Guessing**: Authorization servers MUST generate high-entropy
  `request_uri` values (per RFC 9101 Section 10.2) so attackers cannot guess
  and replay another client's pushed request.
- **Request Object Replay**: Authorization servers SHOULD enforce **one-time
  use** on `request_uri` values so captured browser URLs cannot be replayed.
- **Open Redirection**: Authorization servers MUST only accept new
  `redirect_uri` values in a PAR request from authenticated clients, and MUST
  ensure the authenticated `client_id` matches the `client_id` claim when
  combined with JAR (RFC 9101).
- **Request URI Swapping**: Because an attacker could swap a `request_uri`
  between two authorization sessions (for example, downgrading authentication
  assurance), clients SHOULD still bind sessions with **PKCE (RFC 7636)**, a
  unique `state`, or an OIDC `nonce` inside the pushed payload.
- **Client Policy Drift**: Servers should re-check client policy when the
  `request_uri` is redeemed at the authorization endpoint.

## 4. Operational Notes (`E105`)

- **PAR Does Not Replace PKCE**: PAR protects integrity and confidentiality of
  the _authorization request_, whereas PKCE protects redemption of the
  _authorization code_ at the token endpoint. High-security OAuth 2.0 / OIDC
  profiles (such as FAPI 2.0) require both together.

## 5. Primary References

- IETF RFC 9126 -- OAuth 2.0 Pushed Authorization Requests (September 2021):
  https://www.rfc-editor.org/info/rfc9126/
  | Step / Field | Contract & Semantics |
  | --- | --- |
  | **2. PAR Response (`request_uri`, `expires_in`)** | Server returns a short-lived `request_uri` reference and `expires_in` lifetime in seconds (typically 5-600s). The server does not need to expose request contents to third parties at that URI. |
  | **3. Front-Channel Redirect** | Client redirects the user-agent to the authorization endpoint with only `client_id` and `request_uri`, usable regardless of OIDC `require_request_uri_registration` metadata. |
  | **Enforcement Metadata (`require_pushed_authorization_requests`)** | Boolean discovery and client registration metadata (default `false`); when `true`, the authorization server rejects non-PAR front-channel authorization requests. |
  the _authorization request_, whereas PKCE protects redemption of the
  _authorization code_ at the token endpoint. High-security OAuth 2.0 / OIDC
