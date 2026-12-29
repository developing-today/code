# Research Supplement: RFC 8725 JSON Web Token (JWT) Best Current Practices

- **Batch**: `21513-b93` (`code-producer-seat`)
- **Track / Cells**: Track E (`E121`-`E123`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes JWT cryptographic and validation hardening from [RFC 8725: JSON Web Token Best Current Practices](https://www.rfc-editor.org/info/rfc8725/), [IETF draft-ietf-oauth-rfc8725bis-10](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-rfc8725bis-10), and [OWASP JSON Web Token Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/JSON_Web_Token_Cheat_Sheet.html). It documents algorithm allowlisting, `alg: "none"` and public-key-to-HMAC confusion defenses, single-algorithm key binding, nested JWS/JWE validation, and algorithm selection rules.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Algorithm Verification & Strict Allowlists (Section 3.1)

Because JWTs carry an attacker-controlled `alg` header parameter to enable cryptographic agility, verifiers must never let the token header choose verification behavior:

- **Allowlists Over Blocklists**: Libraries **MUST** let callers configure an explicit allowlist of permitted algorithms and **MUST NOT** execute any algorithm outside that set. Blocklists fail against unexpected, newly deprecated, or misspelled values.
- **One Key, One Algorithm**: Each verification key (for example, looked up via `kid`) **MUST** be bound to exactly one algorithm, and the verifier **MUST** confirm that the token's `alg`/`enc` header matches the algorithm bound to that key at verification time.
- **Key-Type Confusion (`RS256` -> `HS256`)**: Prevents attackers from taking an issuer's RSA public key and forging an `HS256` MAC token signed with the public key bytes as the HMAC key.

### 2.2 `alg: "none"`, Algorithm Hygiene & Nested JWTs (Sections 3.2-3.3)

- **`alg: "none"`**: Libraries **SHOULD NOT** generate or accept unsecured JWTs (`"alg": "none"`) unless explicitly opted in by the caller (appropriate only when end-to-end transport integrity such as TLS already protects the token and signing is intentionally omitted).
- **Algorithm Selection**:
  - Avoid RSA-PKCS1 v1.5 encryption (`RFC 8017` Section 7.2); prefer `RSAES-OAEP` (`RFC 8017` Section 7.1).
  - For ECDSA signing, libraries **SHOULD** use deterministic nonce generation per **RFC 6979** so predictable RNG nonces cannot leak the signing private key.
- **Validate All Nested Operations**: For nested JWTs (e.g., JWS wrapped inside JWE), **both** outer and inner cryptographic operations **MUST** be validated against expected keys/algorithms; libraries **MUST** let verifiers distinguish JWS-signed from JWE-encrypted JWTs so an application expecting a JWS rejects an encrypted-only token.

## 3. Verification Guardrails

| Hazard                                              | Root Cause                                                          | Guardrail                                                                           |
| --------------------------------------------------- | ------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| Signature bypass via `"alg": "none"`                | Verifier trusts header `alg` without allowlist                      | Reject `"alg": "none"` by default; require explicit caller algorithm allowlist      |
| Forged `HS256` tokens using issuer's RSA public key | Verifier passes public key bytes into HMAC when header says `HS256` | Bind every JWK / `kid` to a single algorithm and enforce key-type + `alg` match     |
| Private key recovery on ECDSA signing               | Biased or repeated random `k` nonce during signing                  | Use RFC 6979 deterministic ECDSA (or EdDSA) for JWT issuance                        |
| Partial validation of nested JWE/JWS tokens         | Verifier decrypts outer JWE and skips inner JWS signature check     | Enforce full validation of every cryptographic layer and explicit JWS vs JWE policy |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8725: JSON Web Token Best Current Practices](https://www.rfc-editor.org/info/rfc8725/)
- [IETF draft-ietf-oauth-rfc8725bis-10](https://datatracker.ietf.org/doc/html/draft-ietf-oauth-rfc8725bis-10)
- [OWASP JSON Web Token Cheat Sheet](https://cheatsheetseries.owasp.org/cheatsheets/JSON_Web_Token_Cheat_Sheet.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Signature bypass via `"alg": "none"` | Verifier trusts header `alg` without allowlist | Reject `"alg": "none"` by default; require explicit caller algorithm allowlist |
  | Forged `HS256` tokens using issuer's RSA public key | Verifier passes public key bytes into HMAC when header says `HS256` | Bind every JWK / `kid` to a single algorithm and enforce key-type + `alg` match |
  | Private key recovery on ECDSA signing | Biased or repeated random `k` nonce during signing | Use RFC 6979 deterministic ECDSA (or EdDSA) for JWT issuance |
  | Partial validation of nested JWE/JWS tokens | Verifier decrypts outer JWE and skips inner JWS signature check | Enforce full validation of every cryptographic layer and explicit JWS vs JWE policy |
