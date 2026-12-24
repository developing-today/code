# Research Supplement: RFC 7519 JSON Web Token (JWT) -- Registered Claims & Validation

- **Batch**: `21513-b183` (`code-producer-seat`)
- **Track / Cells**: Track B (`B241`-`B243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7519: JSON Web Token (JWT)](https://www.rfc-editor.org/info/rfc7519/) (and its final Internet-Draft [draft-ietf-oauth-json-web-token-32](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-json-web-token-32)), covering compact serialization, the seven IANA-registered claims in Section 4.1, and normative claim validation rules.

## 2. Compact Structure & Claim Names (`B241`)

- **URL-safe period-delimited parts**: A JWT is represented as a sequence of base64url-encoded parts separated by period (`.`) characters, whose part count follows JWS Compact Serialization (three parts) or JWE Compact Serialization (five parts).
- **Nested and Unsecured JWTs**: A Nested JWT encloses a JWT as the payload or plaintext of an outer JWS or JWE structure; an Unsecured JWT carries claims without integrity protection or encryption and must be explicitly rejected unless the application profile intentionally permits it.
- **Short case-sensitive names**: Claim Names are case-sensitive strings. Section 10.1.1 recommends keeping registered names concise (at most 8 characters without compelling reason) to preserve compact wire encodings.

## 3. Section 4.1 Registered Claim Semantics (`B242`)

All seven registered claims are OPTIONAL at the RFC level; each application profile defines which are mandatory:

- **`iss` (Issuer) & `sub` (Subject)**: Case-sensitive `StringOrURI` values identifying the issuing principal and the subject. `sub` MUST be locally unique within the issuer context or globally unique.
- **`aud` (Audience)**: Identifies intended recipients as either an array of case-sensitive `StringOrURI` strings or, for a single recipient, a single string. When `aud` is present, a processing principal that does not identify itself with a value in `aud` MUST reject the JWT.
- **`exp` (Expiration Time), `nbf` (Not Before), `iat` (Issued At)**: Numeric values containing a `NumericDate`. Processing `exp` requires the current time to be strictly before `exp`; processing `nbf` requires the current time to be after or equal to `nbf`. Implementers MAY allow a small leeway (usually no more than a few minutes) for clock skew.
- **`jti` (JWT ID)**: Case-sensitive unique identifier assigned with negligible collision probability across single or multiple issuers, used to prevent token replay.

## 4. Validation & Interoperability Boundaries (`B243`)

- **Strict JSON & JOSE Header validation**: The decoded JOSE Header MUST be valid JSON syntax, and verifiers MUST validate that it contains only parameters and values whose syntax and semantics are understood and supported (or explicitly specified to be ignored when not understood).
- **Single-string vs array `aud` parsing**: Parsers must accept both a JSON string and a JSON array of strings for `aud` rather than assuming a single JSON type.

## 5. Actionable Engineering Takeaways

1. **Enforce strict `aud` matching whenever present**: Reject tokens whose `aud` claim does not contain the verifier's own configured identifier, handling both string and array representations.
2. **Bound clock-skew leeway on `exp` and `nbf`**: Keep leeway small (for example, <= 60 seconds) and reject missing `exp` in application profiles that require bounded token lifetimes.
3. **Track `jti` with issuer scoping for replay defense**: When consuming one-time or high-value tokens, key replay caches by `(iss, jti)` so multi-issuer environments never collide.

## 6. References

- [RFC 7519: JSON Web Token (JWT) -- RFC Editor](https://www.rfc-editor.org/info/rfc7519/)
- [draft-ietf-oauth-json-web-token-32 -- IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-json-web-token-32)
