# RFC 8410: Algorithm Identifiers for Ed25519, Ed448, X25519, and X448 in X.509 PKI

- **Programme**: Spec-gen producer programme (`#20785`)
- **Story / Cells**: `#21513` -- Track B (`B376`-`B378`), Batch `21513-b284`
- **Primary Source**: https://www.rfc-editor.org/info/rfc8410/

## 1. Scope & Standards Context

RFC 8410 (IETF CURDLE Working Group, Standards Track, August 2018; updated by RFC 9295) defines the X.509 PKIX (`RFC 5280`) `AlgorithmIdentifier` OIDs, `SubjectPublicKeyInfo` encodings, EdDSA signature encoding rules, private key format, and human-readable names for the Curve25519 and Curve448 key agreement (`RFC 7748`) and signature (`RFC 8032`) algorithms.

## 2. Assigned Object Identifiers & Absent Parameters Rule

| Algorithm    | Purpose                     | OID           | Human-Readable Name |
| ------------ | --------------------------- | ------------- | ------------------- |
| `id-X25519`  | Diffie-Hellman (RFC 7748)   | `1.3.101.110` | `X25519`            |
| `id-X448`    | Diffie-Hellman (RFC 7748)   | `1.3.101.111` | `X448`              |
| `id-Ed25519` | EdDSA Signatures (RFC 8032) | `1.3.101.112` | `Ed25519`           |
| `id-Ed448`   | EdDSA Signatures (RFC 8032) | `1.3.101.113` | `Ed448`             |

Key normative encoding constraints in RFC 8410:

- **Parameters MUST be absent**: For all four `AlgorithmIdentifier` OIDs -- including when identifying EdDSA signature algorithms -- the optional `parameters` field **MUST be absent** (never encoded as ASN.1 `NULL`). Including an explicit `NULL` parameter is an invalid encoding (documented in Appendix A).
- **Distinct OIDs per operation**: Unlike older `id-ecPublicKey` certificates that parameterized curves via `EcpkParameters`, RFC 8410 assigns dedicated top-level OIDs that bind both the curve and the cryptographic operation (key agreement vs. signing).

## 3. EdDSA Signature Encoding & Naming Conventions

- **Opaque signature bit string**: For Ed25519 and Ed448 signatures in X.509 certificates and CRLs, the signature value is the raw opaque byte string `ENC(R) || ENC(S)` as defined in Section 3.3 of RFC 8032, placed directly in the ASN.1 `BIT STRING` without an inner ASN.1 `SEQUENCE` wrapper (unlike ECDSA).
- **Display naming (Section 8)**: Implementations should display the specific curve string (`X25519`, `X448`, `Ed25519`, `Ed448`) whenever the curve is known, falling back to `EdDSA` only when referring generically to a signing key or signature without curve context.
- **Relationship to RFC 9295**: RFC 9295 subsequently updated RFC 8410 to clarify `keyUsage` bit constraints (restricting `keyAgreement` vs. `digitalSignature`/`keyCertSign`/`cRLSign`) and disallow invalid key-usage combinations.

## 4. Operational & Spec-Gen Takeaways

- **Strict DER validation**: Certificate parsers and generators must reject `AlgorithmIdentifier` encodings for `1.3.101.110`-`113` that carry ASN.1 `NULL` or non-absent parameters.
- **No inner DER signature wrapper**: Signature verifiers must pass the `BIT STRING` octets directly as `ENC(R) || ENC(S)` rather than attempting ASN.1 `Ecdsa-Sig-Value` decoding.
