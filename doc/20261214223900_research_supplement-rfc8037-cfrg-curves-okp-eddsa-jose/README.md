# Research Supplement: RFC 8037 -- CFRG Curves (`OKP`, `EdDSA`, `X25519`/`X448`) in JOSE

- **Batch**: `21513-b178` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B235`-`B237`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 8037: CFRG Elliptic Curve Diffie-Hellman (ECDH) and Signatures in JSON Object Signing and Encryption (JOSE)](https://www.rfc-editor.org/info/rfc8037/) (I. Liusvaara, January 2017, Standards Track, DOI `10.17487/RFC8037`, updated by RFC 9864), [`draft-ietf-jose-cfrg-curves-06`](https://datatracker.ietf.org/doc/html/draft-ietf-jose-cfrg-curves-06), and [JWTs: Which Signing Algorithm Should I Use?](https://www.scottbrady.io/jose/jwts-which-signing-algorithm-should-i-use).

## 2. `OKP` Key Type & `EdDSA` Algorithm (`B235`)

- **Octet string Key Pairs (`"kty": "OKP"`)**: RFC 8037 registers `"kty": "OKP"` for curves whose public (`"x"`) and private (`"d"`) keys are represented as base64url-encoded octet strings rather than affine `(x, y)` coordinates.
- **JWS signing (`"alg": "EdDSA"`)**: Supports RFC 8032 Edwards-curve signatures:
  - **`"crv": "Ed25519"`**: Curve25519 with SHA-512, 32-byte public/private keys, 64-byte raw `R||S` signature (~128-bit security).
  - **`"crv": "Ed448"`**: Curve448-Goldilocks with SHAKE256, 57-byte keys, 114-byte signature (~224-bit security).
- **JWE key agreement (`ECDH-ES`)**: Supports RFC 7748 Montgomery curves **`"X25519"`** (~126-bit strength) and **`"X448"`** (~223-bit strength; pair `X448` with 256-bit symmetric encryption/key-wrap algorithms to avoid downgrading security).

## 3. JWK Thumbprint Canonicalization (`B236`)

- **RFC 7638 thumbprint inputs for `OKP`**: Computing a JWK Thumbprint for an `OKP` key hashes the canonical UTF-8 JSON object containing **only** the three public members in strict lexicographic key order: `{"crv":...,"kty":"OKP","x":...}` (never including `"d"` or optional metadata such as `"kid"` or `"use"`).

## 4. Curve-to-Algorithm Security Guardrails (`B237`)

- **Bind key material to `"crv"`**: Implementations must never separate raw `"x"`/`"d"` octets from their `"crv"` subtype parameter.
- **Enforce strict algorithm-to-curve compatibility**: Reject keys whose `"crv"` does not match the requested operation -- for example, never allow an `"X25519"` key to verify `"EdDSA"` signatures or an `"Ed25519"` key to perform `"ECDH-ES"` key agreement -- to prevent cross-protocol mix-up attacks.

## 5. Actionable Engineering Takeaways

1. **Prefer `EdDSA` (`Ed25519`) for new asymmetric JWT/JWS deployments**: Deterministic signing avoids ECDSA nonce-reuse pitfalls while keeping signatures compact (64 bytes).
2. **Validate both `kty == "OKP"` and exact `crv` against the allowed algorithm set**: Prevents key-type and curve-confusion vulnerabilities in JOSE verifiers.
3. **Compute `OKP` JWK Thumbprints from `{"crv","kty","x"}` only**: Ensures interoperable `kid` generation across JOSE libraries.

## 6. References

- [RFC 8037: CFRG Elliptic Curve Diffie-Hellman (ECDH) and Signatures in JOSE](https://www.rfc-editor.org/info/rfc8037/)
- [IETF Datatracker: `draft-ietf-jose-cfrg-curves-06`](https://datatracker.ietf.org/doc/html/draft-ietf-jose-cfrg-curves-06)
- [Scott Brady: JWTs -- Which Signing Algorithm Should I Use?](https://www.scottbrady.io/jose/jwts-which-signing-algorithm-should-i-use)
