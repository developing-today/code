# RFC 10082: Composite ML-DSA for Use in the Cryptographic Message Syntax (CMS)

- **Status:** Proposed Standard (November 2026)
- **Authors:** M. Ounsworth, J. Gray, J. Klaussner, D. Van Geest (IETF LAMPS)
- **Companion Specification:** RFC 10073 (Composite ML-DSA algorithms and OIDs), RFC 5652 (CMS)
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc10082/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10082 specifies conventions for using the 18 Composite Module-Lattice-Based Digital Signature Algorithm (Composite ML-DSA) combinations defined in RFC 10073 within the Cryptographic Message Syntax (CMS, RFC 5652). Each composite algorithm pairs FIPS 204 ML-DSA with a traditional signature algorithm (RSASSA-PSS, RSASSA-PKCS1-v1.5, ECDSA, Ed25519, or Ed448) so CMS `SignedData` structures achieve hybrid post-quantum and classical signature security.

## 2. Composite Algorithm OIDs and Paired Pre-Hash Digests

All 18 Composite ML-DSA OIDs reside under the arc `1.3.6.1.5.5.7.6.{37..54}`. Composite ML-DSA supports **pre-hash mode only**; every OID binds a fixed pre-hash digest algorithm.

| OID Arc Suffix               | Composite Family                                                                                                 | Paired CMS `digestAlgorithm`          |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------- |
| `37`, `38`, `40`             | `id-MLDSA44-*` (3 of 4 ML-DSA-44 variants)                                                                       | `id-sha256`                           |
| `39`                         | `id-MLDSA44-*` (remaining ML-DSA-44 variant)                                                                     | `id-sha512`                           |
| `41`..`48`                   | `id-MLDSA65-*` (8 variants: RSA-PSS, RSA-PKCS1-v1.5, ECDSA P-256/P-384/brainpoolP256r1/brainpoolP384r1, Ed25519) | `id-sha512`                           |
| `49`, `50`, `52`, `53`, `54` | `id-MLDSA87-*` (RSA, ECDSA P-384/P-521/brainpoolP384r1 variants)                                                 | `id-sha512`                           |
| `51`                         | `id-MLDSA87-Ed448-SHAKE256`                                                                                      | `id-shake256` (64-byte digest output) |

### AlgorithmIdentifier Encoding Rules

- For every Composite ML-DSA `AlgorithmIdentifier` used in `SignerInfo.signatureAlgorithm`, the `parameters` field **MUST** be absent.
- For the paired `digestAlgorithm` (`id-sha256`, `id-sha512`, or `id-shake256`), the `parameters` field **MUST** be omitted.
- The Composite ML-DSA context string is the empty string (`""`).

## 3. CMS SignedData Processing Rules

### 3.1 Digest Algorithm Selection and Single-Pass Verification

- `SignerInfo.digestAlgorithm` **SHALL** match the pre-hash digest bound to the selected Composite ML-DSA OID.
- `SignedData.digestAlgorithms` **SHOULD** include the matching digest algorithm identifier to enable single-pass streaming verification.
- If a verifier encounters a `SignerInfo.digestAlgorithm` that does not match the composite OID's pre-hash digest, the verifier **SHOULD** reject the CMS structure as invalid (it **MAY** verify using the composite OID's pre-hash algorithm for interoperability).

### 3.2 Signed Attributes (`signedAttrs`)

- Including `signedAttrs` is preferred. When present, `signedAttrs` is DER-encoded as an EXPLICIT `SET OF Attribute` and **MUST** contain at least `content-type` and `message-digest`.
- Signers **SHOULD** include the `CMSAlgorithmProtection` attribute (RFC 6211) to bind `digestAlgorithm` and `signatureAlgorithm` against downgrade or substitution attacks.
- Per RFC 8933, the same digest algorithm **MUST** be used both to hash `encapContentInfo.eContent` (for `message-digest`) and to hash the DER-encoded `signedAttrs` for signing.

## 4. Security Considerations

- **PRNG Quality:** Key generation and signing security depend on high-entropy random number generation meeting FIPS 204 requirements.
- **Signature Size and DoS Risk:** Composite ML-DSA signatures are substantially larger than classical ECDSA or Ed25519 signatures, and signing/verification cost is higher. Implementations verifying untrusted CMS envelopes should enforce message size limits and resource budgets to mitigate denial-of-service amplification.

## 5. IANA and ASN.1 Module Registration

- **Module Name:** `Composite-MLDSA-CMS-2026`
- **Assigned Identifier:** `id-mod-composite-mldsa-cms-2026` = decimal `88` in the SMI Security for S/MIME Module Identifier registry (`1.2.840.113549.1.9.16.0.88`).
- **Information Object Sets Expanded:** `SignatureAlgorithmSet` and `SMimeCaps`.

## 6. Conformance Checklist

1. Omit `AlgorithmIdentifier.parameters` for both Composite ML-DSA `signatureAlgorithm` and the paired `digestAlgorithm`.
2. Enforce the exact OID-to-digest mapping (`id-sha256` for `.37/.38/.40`, 64-byte `id-shake256` for `.51`, `id-sha512` for all other 14 OIDs).
3. Use an empty context string and prefer `signedAttrs` with `content-type`, `message-digest`, and RFC 6211 `CMSAlgorithmProtection`.
4. Reject mismatched `SignerInfo.digestAlgorithm` values unless an explicit interoperability policy permits fallback verification.
