# Research Supplement: JSON Web Key (`RFC 7517`), JWK Thumbprints (`RFC 7638`) & Thumbprint URIs (`RFC 9278`)

- **Batch**: `21513-b107` (`code-producer-seat`)
- **Track / Cells**: Track E (`E139`-`E141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes JWK and JWK Set structure, key rotation rules, and deterministic key thumbprints from [RFC 7517: JSON Web Key (JWK)](https://www.rfc-editor.org/info/rfc7517/) (May 2015), [RFC 9278: JWK Thumbprint URI](https://www.rfc-editor.org/info/rfc9278/) (August 2022, referencing RFC 7638), and [Understanding JWKS and Key Rotation](https://supertokens.com/blog/understanding-jwks).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Core JWK Parameters (`RFC 7517` Section 4 & Section 5)

A JWK Set is a JSON object with a `"keys"` array of JWK objects. Key parameters include:

- **`kty` (Required)**: Key type family (`RSA`, `EC`, `OKP` per RFC 8037). Verifiers SHOULD ignore keys with unrecognized `kty` values so new key families can be introduced without breaking older clients.
- **`kid` (Optional, operationally essential)**: Case-sensitive string matched against a JWS/JWT header's `kid` to select the verification key; keys within a JWK Set SHOULD carry distinct `kid` values.
- **`use` vs `key_ops`**: `use` declares broad public-key intent (`"sig"` or `"enc"`), while `key_ops` provides finer-grained operations (e.g., `["verify"]`); RFC 7517 advises not combining `use` and `key_ops` on the same JWK.
- **`alg` & X.509 Fields**: Optional `alg` pins the single algorithm (e.g., `RS256`, `ES256`); `x5c` carries a standard base64 (not base64url) X.509 chain, and `x5t#S256` carries the SHA-256 certificate thumbprint.
- **Public-Only Publication**: Public JWK Sets MUST NEVER expose private or symmetric parameters (`d`, `p`, `q`, `k`).

### 2.2 Deterministic Key Identifiers (`RFC 7638` & `RFC 9278`)

- **JWK Thumbprint (`RFC 7638`)**: Computes a base64url-encoded (unpadded) hash (typically SHA-256) over the lexicographically ordered required public members of a JWK (e.g., `crv`, `kty`, `x`, `y` for EC), producing a stable, collision-resistant identifier suitable for `kid` or DPoP `jkt` confirmation claims.
- **JWK Thumbprint URI (`RFC 9278`)**: Formats a JWK Thumbprint as a URI under `urn:ietf:params:oauth:jwk-thumbprint:<hash-alg>:<thumbprint>` (e.g., `urn:ietf:params:oauth:jwk-thumbprint:sha-256:...`), distinguishing key-derived identifiers from other URI namespaces such as DIDs.

### 2.3 Safe `jwks_uri` Verification & Rotation Flow

1. Extract `alg` and `kid` from the JWT header without trusting either yet; check `alg` against a strict server-side allowlist (rejecting `none`).
2. Look up `kid` in the cached JWK Set and confirm the key's `kty`, `use`/`key_ops`, and `alg` match the token.
3. On an unknown `kid` cache miss, refetch `jwks_uri` **at most once with rate-limiting / backoff** to avoid DoS amplification via forged random `kid` headers.

## 3. Architecture & Operational Guardrails

| Hazard                                        | Root Cause                                                                | Guardrail                                                                                                   |
| --------------------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| Cache-busting DoS against `jwks_uri`          | Verifier unconditionally refetches `jwks_uri` on every unrecognized `kid` | Rate-limit / cooldown `jwks_uri` refreshes and cap negative-cache misses                                    |
| Private key exposure in public JWKS           | Serializing full keypair structs directly into the `keys` array           | Strip private/symmetric fields (`d`, `p`, `q`, `k`) at serialization and add a CI check rejecting them      |
| Ambiguous or colliding `kid` across rotations | Reusing static `kid` strings or allowing arbitrary non-URI-safe values    | Derive `kid` from the RFC 7638 SHA-256 JWK Thumbprint so every distinct key gets a unique, deterministic ID |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7517: JSON Web Key (JWK) -- RFC Editor](https://www.rfc-editor.org/info/rfc7517/)
- [RFC 9278: JWK Thumbprint URI (referencing RFC 7638) -- RFC Editor](https://www.rfc-editor.org/info/rfc9278/)
- [What Is a JWKS? JSON Web Key Sets Explained -- SuperTokens](https://supertokens.com/blog/understanding-jwks)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Cache-busting DoS against `jwks_uri` | Verifier unconditionally refetches `jwks_uri` on every unrecognized `kid` | Rate-limit / cooldown `jwks_uri` refreshes and cap negative-cache misses |
  | Private key exposure in public JWKS | Serializing full keypair structs directly into the `keys` array | Strip private/symmetric fields (`d`, `p`, `q`, `k`) at serialization and add a CI check rejecting them |
  | Ambiguous or colliding `kid` across rotations | Reusing static `kid` strings or allowing arbitrary non-URI-safe values | Derive `kid` from the RFC 7638 SHA-256 JWK Thumbprint so every distinct key gets a unique, deterministic ID |
