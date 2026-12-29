# RFC 9935: Internet X.509 Public Key Infrastructure - Algorithm Identifiers for ML-KEM

- **RFC:** 9935
- **Title:** Internet X.509 Public Key Infrastructure - Algorithm Identifiers for the Module-Lattice-Based Key-Encapsulation Mechanism (ML-KEM)
- **Status:** Proposed Standard (IETF Standards Track; LAMPS WG, Security Area)
- **Published:** March 2026
- **Authors:** S. Turner (sn3rd), P. Kampanakis (AWS), J. Massimo (AWS), B. E. Westerbaan (Cloudflare)
- **DOI:** `10.17487/RFC9935`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9935/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope & Applicability (Section 1)

RFC 9935 specifies X.509 PKIX (RFC 5280) algorithm identifiers, `SubjectPublicKeyInfo` conventions, key usage rules, and `OneAsymmetricKey` (RFC 5958) private key encodings for **ML-KEM** (FIPS 203), NIST's post-quantum Key Encapsulation Mechanism (note: ML-KEM is **not** wire-compatible with pre-standardization Kyber). ML-KEM X.509 certificates are intended for protocols where the certified public key encapsulates a shared secret for symmetric payload encryption (such as CMS in RFC 9936). Use in TLS as end-entity identity certificates would require protocol-level changes (e.g., KEMTLS).

## 2. Algorithm Identifiers & Parameter Sizes (Section 3, Appendix B)

All ML-KEM `AlgorithmIdentifier` values MUST use the NIST CSOR `kems` OID arc (`2.16.840.1.101.3.4.4`) and the `parameters` field MUST be **absent** (not `NULL`):

| Parameter Set | NIST Level        | OID                                             | Encap. Key (bytes) | Decap. Key (bytes) | Ciphertext (bytes) | Shared Secret (bytes) |
| ------------- | ----------------- | ----------------------------------------------- | ------------------ | ------------------ | ------------------ | --------------------- |
| `ML-KEM-512`  | Level 1 (AES-128) | `2.16.840.1.101.3.4.4.1` (`id-alg-ml-kem-512`)  | 800                | 1632               | 768                | 32                    |
| `ML-KEM-768`  | Level 3 (AES-192) | `2.16.840.1.101.3.4.4.2` (`id-alg-ml-kem-768`)  | 1184               | 2400               | 1088               | 32                    |
| `ML-KEM-1024` | Level 5 (AES-256) | `2.16.840.1.101.3.4.4.3` (`id-alg-ml-kem-1024`) | 1568               | 3168               | 1568               | 32                    |

## 3. Subject Public Key & Key Usage (Sections 4-5)

- **`SubjectPublicKeyInfo`:** `subjectPublicKey` is a DER `BIT STRING` containing the raw ML-KEM encapsulation key octets with **no inner ASN.1 wrapping** (exact lengths: 800, 1184, or 1568 octets).
- **Standalone ASN.1 Public Keys:** Outside `SubjectPublicKeyInfo`, public keys may use `ML-KEM-{512,768,1024}-PublicKey ::= OCTET STRING (SIZE (800|1184|1568))`.
- **`keyUsage` Extension (Section 5):** If the X.509 `keyUsage` extension (RFC 5280 Section 4.2.1.3) is present in an ML-KEM certificate, **`keyEncipherment` MUST be the ONLY bit set**.

## 4. Private Key Format in `OneAsymmetricKey` (Sections 6-7)

Inside `OneAsymmetricKey.privateKey` (RFC 5958 `OCTET STRING`), the DER-encoded `ML-KEM-{512,768,1024}-PrivateKey` is a `CHOICE` with three representations:

```asn1
ML-KEM-512-PrivateKey ::= CHOICE {
    seed        [0] OCTET STRING (SIZE (64)),
    expandedKey     OCTET STRING (SIZE (1632)),
    both            SEQUENCE {
        seed        OCTET STRING (SIZE (64)),
        expandedKey OCTET STRING (SIZE (1632))
    }
}
```

(For `ML-KEM-768` and `ML-KEM-1024`, `expandedKey` size is `2400` and `3168` bytes respectively; `seed` is always 64 bytes -- 66 bytes DER-encoded with tag `0x80` and length `0x40`.)

- **Tag-Based Parsing:** Parsers MUST dispatch on the explicit ASN.1 tag -- context-specific `IMPLICIT [0]` (`0x80`) for `seed`, `OCTET STRING` (`0x04`) for `expandedKey`, and `SEQUENCE` (`0x30`) for `both` -- rather than length heuristics.
- **Seed Preference:** The 64-byte **`seed` format is RECOMMENDED** because it is compact, deterministically regenerates both `ek` and `dk` via FIPS 203 `ML-KEM.KeyGen_internal(d, z)` (Algorithm 16, splitting the 64-byte seed into 32-byte `d` and 32-byte `z`), and cannot be recovered once discarded (expansion is one-way).
- **FIPS 203 API Guidance (Section 7):** Implementations should expose an extended `Algorithm 19b` returning `(ek, dk, d, z)` and promote `Algorithm 16` (`ML-KEM.KeyGen_internal`) as a callable API for seed expansion.

## 5. Private Key Consistency Testing (Section 8)

- **`both` Variant Check:** Recipients receiving `both` SHOULD re-expand `seed` via `ML-KEM.KeyGen_internal(d, z)` and verify bytewise equality with `expandedKey`. If performed and mismatched (including mismatches solely in the implicit rejection secret `z`), the recipient MUST reject the private key as malformed.
- **`expandedKey` Hash Check:** Per FIPS 203 Section 7.3, recipients MUST perform the encapsulation key hash check `H(ek)` before using an `expandedKey`.

## 6. Security & IANA Considerations (Sections 9-10)

- **Randomness:** Seed generation MUST use a CSPRNG meeting FIPS 203 Section 3.3 requirements.
- **Binding Properties:** Per CDM23/KEMMY24, ML-KEM with `expandedKey` provides `LEAK-BIND-K-PK` and `LEAK-BIND-K-CT` security, but neither `MAL-BIND-K-CT` nor `MAL-BIND-K-PK`. Storing/importing via the 64-byte `seed` format upgrades binding security to include `MAL-BIND-K-CT` (though still not `MAL-BIND-K-PK`).
- **IANA Considerations (Section 10):** Assigned OID `121` (`id-mod-x509-ml-kem-2025`, full OID `1.3.6.1.5.5.7.0.121`) in the SMI Security for PKIX Module Identifier registry for the Appendix A ASN.1 module `X509-ML-KEM-2025`.

## 7. Conformance Checklist

- [ ] Encode `AlgorithmIdentifier` with `2.16.840.1.101.3.4.4.{1,2,3}` and strictly **absent** `parameters`.
- [ ] Encode `SubjectPublicKeyInfo.subjectPublicKey` as raw 800/1184/1568-byte `BIT STRING` without inner ASN.1 wrapping.
- [ ] Enforce `keyUsage == { keyEncipherment }` exclusively when `keyUsage` is present.
- [ ] Parse `OneAsymmetricKey.privateKey` `CHOICE` strictly by ASN.1 tag (`0x80` / `0x04` / `0x30`), preferring `seed` export.
- [ ] Reject inconsistent `both` keys (including `z`-only mismatches) and enforce FIPS 203 Section 7.3 `H(ek)` hash checks on `expandedKey`.
