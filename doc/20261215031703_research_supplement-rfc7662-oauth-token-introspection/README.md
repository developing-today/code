# Research Supplement: RFC 7662 OAuth 2.0 Token Introspection -- `active` Semantics & Opacity

- **Batch**: `21513-b187` (`code-producer-seat`)
- **Track / Cells**: Track B (`B247`-`B249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7662: OAuth 2.0 Token Introspection](https://www.rfc-editor.org/info/rfc7662/) and the ACE OAuth profile context in [draft-ietf-ace-oauth-authz-07](https://datatracker.ietf.org/doc/html/draft-ietf-ace-oauth-authz-07), detailing how protected resource servers query an authorization server to validate opaque or dynamically revocable tokens.

## 2. Introspection Request Parameters (`B247`)

- **`token` (REQUIRED)**: The string value of the OAuth 2.0 access token or refresh token to inspect. All protocol parameter names and values are case-sensitive unless otherwise specified.
- **`token_type_hint` (OPTIONAL)**: A hint (such as `access_token` or `refresh_token`) that helps the authorization server optimize its internal lookup index; servers still check other token types if the hint does not match.

## 3. Response Structure & Mandatory `active` Claim (`B248`)

- **`active` (REQUIRED boolean)**: The single required top-level member in the JSON response (registered in the IANA OAuth Token Introspection Response registry), indicating whether the token is currently valid, issued by this authorization server, not expired, and not revoked.
- **Optional metadata fields**: When `active` is `true`, the response may include `scope` (space-separated string), `client_id`, `username` (human-readable resource owner ID), `token_type`, and JWT-aligned fields from RFC 7519: `exp`, `iat`, `nbf` (integer seconds since Unix epoch UTC), `sub`, `aud`, `iss`, and `jti`, plus service-specific top-level extensions.

## 4. Inactive-Token Opacity & Trade-Offs vs Self-Contained JWTs (`B249`)

- **Uniform `{"active": false}` response**: If a token is expired, revoked, malformed, unknown, or the calling resource server is not authorized to inspect it, the authorization server MUST respond with `active` set to `false` rather than leaking error distinctions or metadata -- preventing token-probing and enumeration attacks.
- **When to choose introspection**: Introspection adds a network round-trip per uncached validation, making it ideal when immediate revocation or dynamic authorization state matters (or when access tokens are opaque reference tokens rather than self-contained JWTs).

## 5. Actionable Engineering Takeaways

1. **Always check `active === true` before reading any other response field**: Never assume presence of `sub` or `scope` implies an active token, and return `{"active": false}` with zero extra metadata on every invalid/revoked lookup.
2. **Authenticate resource servers calling `/introspect`**: Prevents unauthorized callers from using the introspection endpoint as an oracle to scan valid tokens or harvest `username`/`scope` metadata.
3. **Cache active introspection results strictly below `min(ttl, exp - now)`**: Balances latency against revocation propagation windows.

## 6. References

- [RFC 7662: OAuth 2.0 Token Introspection -- RFC Editor](https://www.rfc-editor.org/info/rfc7662/)
- [draft-ietf-ace-oauth-authz-07: Dynamic Authorization & Reference Token Introspection](https://datatracker.ietf.org/doc/html/draft-ietf-ace-oauth-authz-07)
