# Research Supplement: `RFC 7516` -- JSON Web Encryption (JWE), Compact/JSON Serialization & AEAD CEK Model

- **Batch**: `21513-b109` (`code-producer-seat`)
- **Track / Cells**: Track E (`E142`-`E144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes JWE cryptographic structure, Compact vs JSON Serialization, and header parameter semantics from [RFC 7516: JSON Web Encryption (JWE)](https://datatracker.ietf.org/doc/html/rfc7516) (May 2015, Jones & Hildebrand) and the [Authlib `joserfc` RFC 7516 Reference](https://jose.authlib.org/en/rfc/7516/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Two-Layer Key Management (`alg`) & AEAD Content Encryption (`enc`)

RFC 7516 separates key establishment from payload encryption via two mandatory header parameters:

- **`alg` (Required)**: Key management algorithm used to encrypt, wrap, or derive the **Content Encryption Key (CEK)** (for direct encryption algorithms like `dir`, the JWE Encrypted Key is the empty octet sequence).
- **`enc` (Required)**: Authenticated Encryption with Associated Data (AEAD) algorithm that encrypts the plaintext with the CEK and Initialization Vector (IV) to produce both the ciphertext and the **Authentication Tag**, binding the JWE Protected Header as Additional Authenticated Data (AAD).

### 2.2 Five-Part JWE Compact Serialization

Designed for single-recipient, URL-safe transport, JWE Compact Serialization concatenates five Base64URL-encoded segments separated by `.`:
`BASE64URL(UTF8(JWE Protected Header)) || '.' || BASE64URL(JWE Encrypted Key) || '.' || BASE64URL(JWE Initialization Vector) || '.' || BASE64URL(JWE Ciphertext) || '.' || BASE64URL(JWE Authentication Tag)`

### 2.3 Multi-Recipient JWE JSON Serialization & Header Parameters

- **JSON Serialization**: Represents a JWE as a JSON object with `protected`, optional shared `unprotected`, `iv`, `ciphertext`, `tag`, and a `recipients` array where each entry holds its own `encrypted_key` and optional per-recipient `header`.
- **Key Header Parameters**: `kid` (key selector), `jwk`/`jku` (embedded/referenced key), `apu`/`apv` (ECDH PartyU/PartyV agreement info), `typ`/`cty` (type hints), `zip` (optional pre-encryption compression such as `DEF`), and `crit` (critical extensions that recipients MUST understand or reject).

## 3. Architecture & Operational Guardrails

| Hazard                                | Root Cause                                                                                  | Guardrail                                                                                                               |
| ------------------------------------- | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Compression oracle / zip-bomb attacks | Enabling `zip: "DEF"` on attacker-influenced plaintexts or decompressing unbounded payloads | Avoid `zip` on sensitive/mixed-trust payloads and enforce strict decompressed-byte limits if `zip` is permitted         |
| Algorithm downgrade or key confusion  | Accepting arbitrary `alg`/`enc` pairs from untrusted JWE headers                            | Validate both `alg` and `enc` against an explicit server-side allowlist before attempting CEK unwrap or AEAD decryption |
| Unauthenticated metadata tampering    | Relying on `unprotected` or per-recipient JSON headers for security decisions               | Place security-critical parameters inside the integrity-protected `protected` header covered by AEAD AAD                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 7516: JSON Web Encryption (JWE) -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc7516)
- [RFC 7516 Reference -- joserfc / Authlib](https://jose.authlib.org/en/rfc/7516/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Compression oracle / zip-bomb attacks | Enabling `zip: "DEF"` on attacker-influenced plaintexts or decompressing unbounded payloads | Avoid `zip` on sensitive/mixed-trust payloads and enforce strict decompressed-byte limits if `zip` is permitted |
  | Algorithm downgrade or key confusion | Accepting arbitrary `alg`/`enc` pairs from untrusted JWE headers | Validate both `alg` and `enc` against an explicit server-side allowlist before attempting CEK unwrap or AEAD decryption |
  | Unauthenticated metadata tampering | Relying on `unprotected` or per-recipient JSON headers for security decisions | Place security-critical parameters inside the integrity-protected `protected` header covered by AEAD AAD |
