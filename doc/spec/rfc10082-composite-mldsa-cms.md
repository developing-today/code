# RFC 10082: Composite Module-Lattice-Based Digital Signature Algorithm (ML-DSA) for Use in the Cryptographic Message Syntax (CMS)

- **Document:** RFC 10082 (Proposed Standard, November 2026)
- **Authors:** M. Ounsworth, J. Gray, J. Klaussner, D. Van Geest
- **Working Group / Area:** LAMPS (Limited Additional Mechanisms for PKIX and SMIME) / Security Area (SEC)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10082/
- **DOI:** https://doi.org/10.17487/RFC10082
- **Related Specifications:** RFC 5652 (CMS), RFC 5754 (SHA-2 in CMS), RFC 5911 (CMS ASN.1 Modules), RFC 6211 (CMSAlgorithmProtection), RFC 8702 (SHAKE in CMS), RFC 8933, RFC 10073 (Composite ML-DSA for X.509 PKI), FIPS 204 (ML-DSA)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 10082 specifies the conventions for using **Composite ML-DSA** hybrid post-quantum/traditional digital signature algorithms (defined in RFC 10073, combining FIPS 204 ML-DSA with RSASSA-PKCS1-v1.5, RSASSA-PSS, ECDSA, Ed25519, or Ed448) within the **Cryptographic Message Syntax (CMS)** (`RFC 5652`).

## 2. Composite ML-DSA Algorithm Identifiers (Section 2)

The same `AlgorithmIdentifier` identifies both a Composite ML-DSA public key and its signature algorithm. The `parameters` field **MUST be absent**. All 18 OIDs reside under `id-pkix` `alg(6)` (`1.3.6.1.5.5.7.6.*`):

| OID Arc (`1.3.6.1.5.5.7.6.X`) | Signature Algorithm Identifier            | Required CMS Pre-Hash Digest   |
| ----------------------------- | ----------------------------------------- | ------------------------------ |
| 37                            | `id-MLDSA44-RSA2048-PSS-SHA256`           | `id-sha256`                    |
| 38                            | `id-MLDSA44-RSA2048-PKCS15-SHA256`        | `id-sha256`                    |
| 39                            | `id-MLDSA44-Ed25519-SHA512`               | `id-sha512`                    |
| 40                            | `id-MLDSA44-ECDSA-P256-SHA256`            | `id-sha256`                    |
| 41                            | `id-MLDSA65-RSA3072-PSS-SHA512`           | `id-sha512`                    |
| 42                            | `id-MLDSA65-RSA3072-PKCS15-SHA512`        | `id-sha512`                    |
| 43                            | `id-MLDSA65-RSA4096-PSS-SHA512`           | `id-sha512`                    |
| 44                            | `id-MLDSA65-RSA4096-PKCS15-SHA512`        | `id-sha512`                    |
| 45                            | `id-MLDSA65-ECDSA-P256-SHA512`            | `id-sha512`                    |
| 46                            | `id-MLDSA65-ECDSA-P384-SHA512`            | `id-sha512`                    |
| 47                            | `id-MLDSA65-ECDSA-brainpoolP256r1-SHA512` | `id-sha512`                    |
| 48                            | `id-MLDSA65-Ed25519-SHA512`               | `id-sha512`                    |
| 49                            | `id-MLDSA87-ECDSA-P384-SHA512`            | `id-sha512`                    |
| 50                            | `id-MLDSA87-ECDSA-brainpoolP384r1-SHA512` | `id-sha512`                    |
| 51                            | `id-MLDSA87-Ed448-SHAKE256`               | `id-shake256` (64-byte digest) |
| 52                            | `id-MLDSA87-RSA3072-PSS-SHA512`           | `id-sha512`                    |
| 53                            | `id-MLDSA87-RSA4096-PSS-SHA512`           | `id-sha512`                    |
| 54                            | `id-MLDSA87-ECDSA-P521-SHA512`            | `id-sha512`                    |

## 3. SignedData and SignerInfo Conventions (Section 3)

### 3.1 Pre-Hashing Mode Only (Section 3.1)

- Composite ML-DSA supports **pre-hash mode only** (unlike pure-mode ML-DSA in RFC 9882).
- Each Composite ML-DSA algorithm binds to a single fixed pre-hash digest algorithm named in its identifier.
- The CMS digest algorithm **SHALL** match the Composite ML-DSA algorithm's pre-hash digest algorithm. Internal component hashes (for example, SHA-384 inside the ECDSA component of `id-MLDSA87-ECDSA-P384-SHA512`) are irrelevant to CMS `digestAlgorithm`.

### 3.2 SignedData `digestAlgorithms` (Section 3.2)

- `SignedData.digestAlgorithms` **SHOULD** include the corresponding pre-hash digest OID from Table 1 to enable single-pass signature verification.

### 3.3 Signature Generation and Verification (Section 3.3)

- **Without `signedAttrs`:** Computed over the value octets of `encapContentInfo.eContent` (`OCTET STRING`), excluding tag and length octets (RFC 5652 Section 5.4).
- **With `signedAttrs` (preferred):** Computed over the complete DER encoding of `SignedAttrs` using an `EXPLICIT SET OF` tag (not the `IMPLICIT [0]` tag on the wire). `signedAttrs` **MUST** contain at least `content-type` and `message-digest`.
- **Context String:** When used per RFC 10082, the Composite ML-DSA context string **MUST** be set to the empty string.

### 3.4 `SignerInfo` Field Rules (Section 3.4)

- **`digestAlgorithm`:** **MUST** match the pre-hash algorithm from Table 1. Per RFC 8933, when `signedAttrs` is present, the same digest algorithm **MUST** hash both `encapContentInfo.eContent` (for `message-digest`) and the DER-encoded `signedAttrs`. For `id-sha256`, `id-sha512`, and `id-shake256`, the `parameters` field **MUST** be omitted; for `id-shake256`, the digest output length **MUST** be 64 bytes.
- **`signatureAlgorithm`:** **MUST** contain one of the 18 Composite ML-DSA OIDs with `parameters` absent.
- **`signature`:** Output of RFC 10073 Section 3.2 generation / verified via RFC 10073 Section 3.3 and RFC 5652 Section 5.6.

## 4. Security and IANA Considerations (Sections 4 and 5)

- **Algorithm Protection:** Include `CMSAlgorithmProtection` (RFC 6211) in `signedAttrs` (**SHOULD**) to prevent algorithm substitution attacks.
- **Digest Mismatch Handling:** If `SignerInfo.digestAlgorithm` does not match the Composite ML-DSA pre-hash algorithm, verifiers **SHOULD** reject the CMS message as invalid (though they **MAY** verify using the pre-hash algorithm for backwards compatibility).
- **Operational Sizing & DoS:** Composite ML-DSA signatures are significantly larger and slower to sign than standalone ECDSA/Ed25519/RSA, requiring attention to size-constrained pipelines and signing-rate DoS defenses.
- **IANA Registration:** Assigned decimal `88` (`id-mod-composite-mldsa-cms-2026`) in `"SMI Security for S/MIME Module Identifier (1.2.840.113549.1.9.16.0)"` for ASN.1 module `Composite-MLDSA-CMS-2026` (Appendix A).

## 5. Conformance Checklist

1. Omit `parameters` in both `signatureAlgorithm` and `digestAlgorithm` `AlgorithmIdentifier` values.
2. Enforce exact Table 1 mapping between Composite ML-DSA OID and CMS pre-hash digest (`id-sha256`, `id-sha512`, or 64-byte `id-shake256`).
3. Set the Composite ML-DSA context string to empty when signing/verifying CMS structures.
4. Include `CMSAlgorithmProtection` in `signedAttrs` and reject mismatched `SignerInfo.digestAlgorithm` values by default.
