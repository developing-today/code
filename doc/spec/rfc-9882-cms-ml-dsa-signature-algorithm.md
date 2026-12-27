# RFC 9882: Use of the ML-DSA Signature Algorithm in the Cryptographic Message Syntax (CMS)

- **Identifier:** RFC 9882
- **Status:** Proposed Standard
- **Published:** October 2025
- **Working Group / Area:** LAMPS WG / SEC Area
- **Authors:** B. Salter, A. Raine, D. Van Geest
- **DOI:** `10.17487/RFC9882`
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9882/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Purpose

RFC 9882 specifies the conventions for using the Module-Lattice-Based Digital Signature Algorithm (ML-DSA, NIST FIPS 204) within the Cryptographic Message Syntax (CMS, RFC 5652) `SignedData` content type. It defines `SignerInfo` field encodings, `digestAlgorithm` requirements for signed attributes and direct signing, signature verification rules, and S/MIME capability announcements.

## 2. Pure ML-DSA Mode and OIDs

- **Pure ML-DSA Only:** CMS `SignedData` uses pure ML-DSA (`ML-DSA.Sign` and `ML-DSA.Verify` from FIPS 204) with an empty context string (`ctx = ""`). HashML-DSA is NOT specified for CMS in RFC 9882.
- **Signature Algorithm Identifiers (`signatureAlgorithm`):** Uses the NIST CSOR OIDs (`2.16.840.1.101.3.4.3.17` for `id-ml-dsa-44`, `.18` for `id-ml-dsa-65`, and `.19` for `id-ml-dsa-87`). In all cases, `AlgorithmIdentifier.parameters` MUST be omitted (absent, never ASN.1 `NULL`).
- **External-mu Support:** Signers operating with constrained hardware modules (HSMs) may use FIPS 204 External-mu mode to pre-compute the 64-byte representative `mu` off-device while emitting a standard pure ML-DSA signature.

## 3. CMS `SignedData` and `SignerInfo` Rules

### 3.1 With `signedAttrs` (Preferred)

When `signedAttrs` is present in `SignerInfo`:

1. `signedAttrs` MUST contain at minimum the `content-type` and `message-digest` attributes (RFC 5652 Section 5.3).
2. The `message-digest` attribute is computed over the `encapContentInfo.eContent` value octets using the algorithm named in `SignerInfo.digestAlgorithm`.
3. The ML-DSA signature is computed over the DER encoding of `SignedAttrs` with the EXPLICIT `SET OF` tag (`0x31`, replacing the IMPLICIT `[0]` tag `0xA0`).
4. Signers SHOULD include the `CMSAlgorithmProtection` attribute (RFC 6211) to cryptographically bind `digestAlgorithm` and `signatureAlgorithm` against downgrade attacks.

### 3.2 Without `signedAttrs` (Direct Signing)

When `signedAttrs` is absent:

1. ML-DSA signs the raw `encapContentInfo.eContent` value octets directly (ML-DSA hashes the message internally using SHAKE256).
2. For interoperability with CMS structures that require a `digestAlgorithm` field in `SignerInfo` and `SignedData.digestAlgorithms`, the signer MUST set `digestAlgorithm` to `id-sha512` (SHA-512, parameters omitted).
3. Verifiers MUST ignore `digestAlgorithm` when `signedAttrs` is absent.

## 4. `digestAlgorithm` Requirements (Table 1)

To preserve post-quantum collision resistance matching each ML-DSA security level when `signedAttrs` is present:

| ML-DSA Parameter Set  | Mandatory to Support (MUST)     | Recommended to Support (SHOULD)                    | Suitable Digest Algorithms                                                  |
| --------------------- | ------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------- |
| `ML-DSA-44` (Level 2) | SHA-512 (`id-sha512`, RFC 5754) | SHAKE256 (`id-shake256`, RFC 8702, 512-bit output) | SHA-256, SHA-384, SHA-512, SHA3-256, SHA3-384, SHA3-512, SHAKE128, SHAKE256 |
| `ML-DSA-65` (Level 3) | SHA-512 (`id-sha512`, RFC 5754) | SHAKE256 (`id-shake256`, RFC 8702, 512-bit output) | SHA-384, SHA-512, SHA3-384, SHA3-512, SHAKE256                              |
| `ML-DSA-87` (Level 5) | SHA-512 (`id-sha512`, RFC 5754) | SHAKE256 (`id-shake256`, RFC 8702, 512-bit output) | SHA-512, SHA3-512, SHAKE256                                                 |

- For both `id-sha512` and `id-shake256`, `AlgorithmIdentifier.parameters` MUST be omitted.
- When `id-shake256` is used in CMS per RFC 8702, the fixed output length is 512 bits (64 bytes).

## 5. Signature Value Encoding and S/MIME Capabilities

- **`SignerInfo.signature`:** Contains the raw FIPS 204 signature bytes directly inside the `OCTET STRING` (2420 bytes for `ML-DSA-44`, 3309 bytes for `ML-DSA-65`, 4627 bytes for `ML-DSA-87`).
- **S/MIME Capabilities (`SMIMECapability`):** Advertises `id-ml-dsa-44`, `id-ml-dsa-65`, or `id-ml-dsa-87` with absent `parameters`.

## 6. Security and Operational Considerations

- **Hedged vs. Deterministic Signing:** Implementations SHOULD use the hedged variant of ML-DSA signing by default and SHOULD NOT use deterministic mode in environments where side-channel or fault-injection attacks are a concern.
- **Algorithm Substitution Protection:** Including `CMSAlgorithmProtection` (RFC 6211) prevents an attacker from modifying `digestAlgorithm` or `signatureAlgorithm` fields in `SignerInfo` outside the signed attributes.
- **Large Message Buffering:** Pure ML-DSA requires two passes or internal SHAKE256 streaming over the signed bytes; using `signedAttrs` keeps the ML-DSA input small (the DER `SignedAttrs` block) and allows single-pass streaming of large `eContent` payloads.

## 7. IANA Registrations

- **SMI Security for S/MIME Module Identifier Registry (`1.2.840.113549.1.9.16.0`):** Assigned value `83` for `id-mod-ml-dsa-2024`.
