# Research Supplement: RFC 7518 -- JSON Web Algorithms (JWA) & Key-Size / Verification Constraints

- **Batch**: `21513-b180` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B238`-`B240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7518: JSON Web Algorithms (JWA)](https://www.rfc-editor.org/info/rfc7518/) (M. Jones, May 2015, Standards Track) and [JWT Signing: HS256 vs RS256 Explained](https://www.techcompare.app/glossary/jwt-signing), focusing on JWS signing requirements, fixed-length ECDSA `R||S` encoding, minimum key-size rules, JWE key management (`RSA1_5`, `dir`), and algorithm-confusion defenses.

## 2. JWS Algorithms & Minimum Key Sizes (`B238`)

- **Core JWS signing algorithms**:
  - **`HS256` (Required)**: HMAC with SHA-256 using a symmetric key of at least **256 bits** (matching the hash output size); produces a 32-byte (43 base64url chars) MAC. Because every verifier holds the same signing key, `HS256` fits single-service issuance/verification and should use 32 CSPRNG bytes rather than human passwords (per RFC 8725).
  - **`RS256` (Recommended)**: RSASSA-PKCS1-v1_5 with SHA-256 requiring an RSA key of **2048 bits or larger** (256-byte signature at 2048 bits). Public keys can be distributed safely via JWKS endpoints for third-party verification.
  - **`ES256` (Recommended+)**: ECDSA on NIST P-256 with SHA-256. RFC 7518 specifies encoding `(R, S)` as two fixed 32-octet big-endian sequences (never stripping leading zero octets) concatenated as a **64-octet** signature (`R||S`); verifiers MUST reject any `ES256` signature that is not exactly 64 octets.

## 3. Unsecured JWS (`alg: "none"`) & JWE Key Management (`B239`)

- **Unsecured JWS (`alg: "none"`, Section 3.6)**: Defines an integrity-free JWS carrying an empty octet sequence as its signature. Verifiers must **never** accept `"alg": "none"` for authenticated tokens.
- **JWE key management highlights**:
  - **`RSA1_5` (Section 4.2)**: Encrypts the JWE Content Encryption Key (CEK) with RSAES-PKCS1-v1_5 using a key of **2048 bits or larger**.
  - **`dir` (Direct Encryption)**: Uses an empty octet sequence as the JWE Encrypted Key and encrypts directly with a shared symmetric key (requiring strict key-lifetime and AES-GCM nonce-reuse discipline per Sections 8.2 and 8.4).

## 4. Algorithm-Pinning & Confusion Defenses (`B240`)

- **Never trust the token's `alg` header blindly**: A verifier that selects the verification algorithm from an untrusted JWT header is vulnerable to `"alg": "none"` signature bypasses and RS256-to-HS256 algorithm confusion (treating an RSA public key as an HMAC symmetric key).
- **One key, one algorithm (RFC 8725)**: Pin the expected algorithm(s) explicitly in verifier configuration and bind each JWKS key (`kid`) to a single algorithm.

## 5. Actionable Engineering Takeaways

1. **Use `ES256` (or `Ed25519` per RFC 9864) when external services verify tokens**: Provides asymmetric separation with compact 64-byte signatures vs 256-byte `RS256` signatures.
2. **Enforce minimum key sizes in configuration validators**: Reject HMAC keys `< 256` bits and RSA keys `< 2048` bits at startup.
3. **Hard-code an explicit algorithm allowlist on every JWT verifier**: Reject `"alg": "none"` and disallow symmetric/asymmetric algorithm switching on the same key.

## 6. References

- [IETF RFC 7518: JSON Web Algorithms (JWA)](https://www.rfc-editor.org/info/rfc7518/)
- [TechCompare: JWT Signing -- HS256 vs RS256 Explained](https://www.techcompare.app/glossary/jwt-signing)
