# Research Supplement: RFC 7009 -- OAuth 2.0 Token Revocation

- **Batch**: `21513-b116` (`offset-producer-seat`)
- **Track / Cells**: Track E (`E151`-`E153`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes client-initiated OAuth 2.0 token revocation semantics, hint-fallback lookup rules, idempotent HTTP 200 responses, and cascading invalidation defined in [RFC 7009: OAuth 2.0 Token Revocation](https://www.rfc-editor.org/info/rfc7009/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Revocation Request & `token_type_hint` Fallback

- **Form-Encoded Request (`POST`)**: The client submits `application/x-www-form-urlencoded` parameters containing:
  - `token` (**REQUIRED**): The token to revoke.
  - `token_type_hint` (**OPTIONAL**): Hint (`access_token` or `refresh_token`, registered in the OAuth Token Type Hints registry) to optimize authorization server lookup.
- **Mandatory Full-Type Fallback**: If the authorization server (AS) cannot locate the token using the supplied `token_type_hint`, it **MUST** extend its search across all supported token types (and MAY ignore the hint if it auto-detects token types).

### 2.2 Idempotent HTTP 200 Response, Cascading Revocation & Errors

- **HTTP 200 for Valid or Invalid Tokens (Section 2.2)**: The AS responds with **HTTP 200** both when revocation succeeds AND when the client submits an invalid, expired, or already-revoked token -- because the revocation goal (token unusable) is already satisfied and returning distinct errors would leak token validity. Upon receiving HTTP 200, the client MUST assume revocation is immediate and MUST NOT reuse the token.
- **Cascading Invalidation**: If the revoked token is a **refresh token** and the AS supports access token revocation, the AS **SHOULD** also invalidate all access tokens issued under the same authorization grant. If an **access token** is revoked, the AS **MAY** also revoke its associated refresh token.
- **Error Code (`unsupported_token_type`)**: If the AS does not support revoking the presented token type (e.g., stateless self-contained access tokens), it returns an RFC 6749 Section 5.2 error with `error=unsupported_token_type`.

## 3. Architecture & Operational Guardrails

| Hazard                                                | Root Cause                                                                             | Guardrail                                                                                                        |
| ----------------------------------------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Token validity oracle on logout endpoint              | Returning HTTP 400/404 when a submitted token does not exist or is already revoked     | Always return HTTP 200 for unknown, expired, or already-revoked tokens per RFC 7009 Section 2.2                  |
| Orphaned active access tokens after user logout       | Revoking only the refresh token while ignoring child access tokens from the same grant | Cascade refresh-token revocation to all active access tokens in the same grant (or keep access-token TTLs short) |
| Failed revocation due to mismatched `token_type_hint` | Server searches only the hinted table and stops on miss                                | Always fall back to searching all supported token types when the hint misses                                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7009: OAuth 2.0 Token Revocation -- RFC Editor](https://www.rfc-editor.org/info/rfc7009/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Token validity oracle on logout endpoint | Returning HTTP 400/404 when a submitted token does not exist or is already revoked | Always return HTTP 200 for unknown, expired, or already-revoked tokens per RFC 7009 Section 2.2 |
  | Orphaned active access tokens after user logout | Revoking only the refresh token while ignoring child access tokens from the same grant | Cascade refresh-token revocation to all active access tokens in the same grant (or keep access-token TTLs short) |
  | Failed revocation due to mismatched `token_type_hint` | Server searches only the hinted table and stops on miss | Always fall back to searching all supported token types when the hint misses |
