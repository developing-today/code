# Track E Supplement (E94-E96): OAuth 2.0 Token Introspection (RFC 7662) & Revocation (RFC 7009)

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track E (Web Application & Browser Security) -- `E94`, `E95`, `E96`
- **Created**: 2026-12-12T18:04:00Z

## 1. Scope & Motivation

Self-contained JWT access tokens allow stateless verification at resource
servers, but cannot be immediately invalidated on logout or compromise before
expiration. OAuth 2.0 Token Introspection (RFC 7662) and Token Revocation
(RFC 7009) provide standardized authorization-server endpoints for live token
status checks and explicit grant teardown.

## 2. RFC 7662 Token Introspection Endpoint (`E94`)

| Aspect                       | Normative Requirement (RFC 7662)                                                                                                           | Security Rationale                                                                                                                  |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Request Format**           | `POST /introspect` (`application/x-www-form-urlencoded`) with `token` and optional `token_type_hint` (`access_token` or `refresh_token`)   | Keeps bearer tokens out of URLs and server access logs                                                                              |
| **Mandatory Response Field** | JSON object containing boolean `"active": true \| false` (plus optional `scope`, `client_id`, `sub`, `exp`, `aud`, `iss` only when active) | Single authoritative validity signal; inactive/unknown/unauthorized tokens MUST return only `{"active": false}` without leaking why |
| **Caller Authentication**    | Endpoint MUST require protected-resource or client authentication                                                                          | Prevents unauthenticated token-scanning and metadata disclosure                                                                     |

- **Caller-Scoped Responses**: Section 2.2 of RFC 7662 allows the authorization
  server to tailor introspection responses per authenticated resource server so
  a resource server cannot inspect metadata belonging to unrelated audiences.

## 3. RFC 7009 Token Revocation Endpoint (`E95`)

- **Client Ownership Enforcement**: `POST /revoke` accepts `token` (and
  optional `token_type_hint`). Confidential clients MUST authenticate, and the
  authorization server MUST verify that the token was issued to the calling
  client before revoking it.
- **Refresh vs Access Token Cascade**: Revoking a `refresh_token` SHOULD also
  invalidate associated access tokens issued under the same authorization grant
  (and MUST prevent any in-flight refresh request from minting new tokens).
- **Idempotent HTTP `200 OK` Response**: If the submitted token is invalid,
  already expired, or unknown to the server, the revocation endpoint STILL
  returns `200 OK` so clients cleanly finish logout without leaking token
  existence.

## 4. Architecture & Operational Trade-Offs (`E96`)

- **Opaque vs JWT + Short TTL**: Use opaque tokens with RFC 7662 introspection
  (optionally with short-lived per-token response caching bounded to seconds)
  when immediate revocation is mandatory; if using stateless JWTs, keep access
  token lifetimes short (e.g., 5-15 minutes) and revoke refresh tokens via RFC 7009.
- **Consistent Active-State Propagation**: Ensure any token revoked via RFC
  7009 immediately transitions to `{"active": false}` on subsequent RFC 7662
  introspection calls.

## 5. Primary References

- RFC 7662 -- OAuth 2.0 Token Introspection (IETF Standards Track, October 2015):
  https://www.rfc-editor.org/info/rfc7662/
- RFC 7009 -- OAuth 2.0 Token Revocation (IETF Standards Track, August 2013):
  https://www.rfc-editor.org/rfc/rfc7009
  | Aspect | Normative Requirement (RFC 7662) | Security Rationale |
  | --- | --- | --- |
  | **Request Format** | `POST /introspect` (`application/x-www-form-urlencoded`) with `token` and optional `token_type_hint` (`access_token` or `refresh_token`) | Keeps bearer tokens out of URLs and server access logs |
  | **Caller Authentication** | Endpoint MUST require protected-resource or client authentication | Prevents unauthenticated token-scanning and metadata disclosure |
  token lifetimes short (e.g., 5-15 minutes) and revoke refresh tokens via RFC 7009.
