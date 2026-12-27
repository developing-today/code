# RFC 9881: Internet X.509 PKI -- Algorithm Identifiers for ML-DSA

- **Identifier:** RFC 9881
- **Status:** Proposed Standard
- **Published:** October 2025
- **Working Group / Area:** LAMPS WG / SEC Area
- **Authors:** J. Massimo, P. Kampanakis, S. Turner, B. E. Westerbaan
- **DOI:** `10.17487/RFC9881`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9881/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9881 specifies the conventions for using the Module-Lattice-Based Digital Signature Algorithm (ML-DSA, standardized in NIST FIPS 204) in Internet X.509 Public Key Infrastructure (PKIX) certificates, Certificate Revocation Lists (CRLs), and asymmetric key packages (RFC 5958). It defines Object Identifiers (OIDs), `AlgorithmIdentifier` parameter rules, `SubjectPublicKeyInfo` and `signatureValue` encodings, `keyUsage` constraints, and private key representations.

## 2. Pure ML-DSA Requirement and Compatibility

- **Pure ML-DSA Only:** X.509 certificates and CRLs MUST use pure ML-DSA as defined in FIPS 204. The pre-hash variant HashML-DSA (`id-hash-ml-dsa-*-with-sha512`) MUST NOT be used in X.509 certificates or CRLs (Section 8.3).
- **External-mu Mode:** Environments that require pre-hashing (such as constrained HSMs) can compute the representative `mu` externally using FIPS 204 External-mu mode (documented in Appendix D) while still producing a standard pure ML-DSA signature verifiable under the pure ML-DSA OIDs.
- **Context String (`ctx`):** The ML-DSA context string `ctx` MUST be the empty byte string (`""`).
- **Incompatibility with Dilithium:** Earlier CRYSTALS-Dilithium round submissions are NOT wire-compatible or cryptographically compatible with FIPS 204 ML-DSA.

## 3. Algorithm Identifiers and Parameter Sizes

All three ML-DSA security parameter sets are registered under the NIST CSOR signature algorithms arc `2.16.840.1.101.3.4.3`:

| Parameter Set | NIST Security Category | OID Name       | OID Value                 | Matrix `(k, l)` & `eta` | Public Key (bytes) | Signature (bytes) | Seed (bytes) | Expanded Private Key (bytes) |
| ------------- | ---------------------- | -------------- | ------------------------- | ----------------------- | ------------------ | ----------------- | ------------ | ---------------------------- |
| `ML-DSA-44`   | Level 2                | `id-ml-dsa-44` | `2.16.840.1.101.3.4.3.17` | `(4, 4), eta=2`         | 1312               | 2420              | 32           | 2560                         |
| `ML-DSA-65`   | Level 3                | `id-ml-dsa-65` | `2.16.840.1.101.3.4.3.18` | `(6, 5), eta=4`         | 1952               | 3309              | 32           | 4032                         |
| `ML-DSA-87`   | Level 5                | `id-ml-dsa-87` | `2.16.840.1.101.3.4.3.19` | `(8, 7), eta=2`         | 2592               | 4627              | 32           | 4896                         |

- **`AlgorithmIdentifier.parameters` Rule:** The `parameters` field in `AlgorithmIdentifier` MUST be omitted (absent, NOT ASN.1 `NULL`). Implementations MUST reject certificates or CRLs where `parameters` is present.

## 4. X.509 Certificate, CRL, and Key Usage Encodings

- **`SubjectPublicKeyInfo`:** The `algorithm` field carries `id-ml-dsa-44`, `id-ml-dsa-65`, or `id-ml-dsa-87` with absent parameters. The `subjectPublicKey` `BIT STRING` contains the raw FIPS 204 encoded public key octets directly (no inner ASN.1 wrapper), with zero unused bits.
- **`signatureValue`:** Encodes the raw FIPS 204 signature octets directly inside the `BIT STRING` with zero unused bits (2420, 3309, or 4627 bytes).
- **`keyUsage` Extension Constraints:** When the `keyUsage` extension is present in an ML-DSA certificate:
  - It MUST assert at least one of: `digitalSignature`, `nonRepudiation` (`contentCommitment`), `keyCertSign`, or `cRLSign`.
  - It MUST NOT assert any of: `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, or `decipherOnly`.

## 5. Private Key Format (`OneAsymmetricKey` / RFC 5958)

The `privateKey` `OCTET STRING` inside `OneAsymmetricKey` (RFC 5958) contains the DER encoding of `ML-DSA-44-PrivateKey`, `ML-DSA-65-PrivateKey`, or `ML-DSA-87-PrivateKey`, each defined as an ASN.1 `CHOICE`:

```asn1
ML-DSA-44-PrivateKey ::= CHOICE {
    seed        [0] IMPLICIT OCTET STRING (SIZE (32)),
    expandedKey     OCTET STRING (SIZE (2560)),
    both            SEQUENCE {
        seed        OCTET STRING (SIZE (32)),
        expandedKey OCTET STRING (SIZE (2560))
    }
}
```

- **Tagging:** `seed` uses context-specific implicit primitive tag `0x80` (RECOMMENDED default for compactness and deterministic re-expansion via `ML-DSA.KeyGen_internal`); `expandedKey` uses universal `OCTET STRING` tag `0x04`; `both` uses universal `SEQUENCE` tag `0x30`.
- **Consistency Check (Section 8.2):** When receiving the `both` choice, recipients SHOULD expand `seed` via `ML-DSA.KeyGen_internal(seed)` and compare against `expandedKey`; if they do not match, the recipient MUST reject the private key.

## 6. Security Considerations

- **Seed Confidentiality:** The 32-byte seed `xi` is equivalent to the full expanded private key and MUST be generated with an approved DRBG offering at least 256 bits of entropy and protected identically to long-term signing keys.
- **Fault and Side-Channel Resilience:** Hedged signing (incorporating fresh randomness alongside the message and key) is the recommended default in FIPS 204 to mitigate fault-injection and differential power attacks.
- **Rejecting HashML-DSA:** Enforcing pure ML-DSA prevents downgrade or domain-separation confusion between pre-hashed and pure signing pipelines in PKIX verification.

## 7. IANA Registrations

- **SMI Security for PKIX Module Identifier Registry (`1.3.6.1.5.5.7.0`):** Assigned value `119` for `id-mod-x509-ml-dsa-2025`.
