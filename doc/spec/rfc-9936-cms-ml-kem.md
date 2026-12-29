# RFC 9936: Use of ML-KEM in the Cryptographic Message Syntax (CMS)

- **RFC:** [RFC 9936](https://www.rfc-editor.org/info/rfc9936/)
- **Title:** Use of ML-KEM in the Cryptographic Message Syntax (CMS)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LAMPS WG / Security Area (SEC)
- **Published:** March 2026
- **Authors:** J. Prat (CryptoNext Security), M. Ounsworth (Entrust Limited), D. Van Geest (CryptoNext Security)
- **DOI:** `10.17487/RFC9936`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9936 specifies the conventions for using the NIST FIPS 203 Module-Lattice-Based Key-Encapsulation Mechanism (**ML-KEM**) directly within the Cryptographic Message Syntax (CMS). It applies to CMS `EnvelopedData` (RFC 5652), `AuthenticatedData` (RFC 5652), and `AuthEnvelopedData` (RFC 5083) using the `KEMRecipientInfo` structure carried inside `OtherRecipientInfo` as defined in RFC 9629.

The specification covers the three FIPS 203 parameter sets -- `ML-KEM-512`, `ML-KEM-768`, and `ML-KEM-1024` -- and explicitly notes incompatibility with pre-standard CRYSTALS-Kyber drafts.

## 2. Cryptographic Operations

- **Originator (Encapsulation):** MUST implement `Encapsulate(ek) -> (c, ss)` per FIPS 203 Algorithm 20, taking the recipient's encapsulation key `ek` and producing a ciphertext `c` and a 32-byte shared secret `ss`.
- **Recipient (Decapsulation):** MUST implement `Decapsulate(dk, c) -> ss` per FIPS 203 Algorithm 21. If the recipient's decapsulation key is stored in 64-byte seed form per RFC 9935, the implementation MUST expand the seed into the full decapsulation key using FIPS 203 Algorithm 16 prior to decapsulation.

## 3. KEMRecipientInfo Conventions (Section 2.1)

When conveying ML-KEM in `KEMRecipientInfo` (RFC 9629):

| Field          | Requirement                                                                                                                                                                                                                                           |
| -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `version`      | MUST be `0`.                                                                                                                                                                                                                                          |
| `rid`          | Identifies the recipient's ML-KEM certificate/public key (`IssuerAndSerialNumber` or `SubjectKeyIdentifier`).                                                                                                                                         |
| `kem`          | MUST be `id-alg-ml-kem-512` (`2.16.840.1.101.3.4.4.1`), `id-alg-ml-kem-768` (`2.16.840.1.101.3.4.4.2`), or `id-alg-ml-kem-1024` (`2.16.840.1.101.3.4.4.3`); `parameters` MUST be absent.                                                              |
| `kemct`        | OCTET STRING holding the ML-KEM ciphertext `c`.                                                                                                                                                                                                       |
| `kdf`          | MUST support HKDF with SHA-256 (`id-alg-hkdf-with-sha256`, `1.2.840.113549.1.9.16.3.28`, RFC 8619); `parameters` MUST be absent. HKDF `salt` is the zero-length octet string `""`, and output length `L` MUST match the KEK key size (Section 2.2.1). |
| `kekLength`    | Length in octets of the derived Key-Encryption Key (KEK), matching the selected `wrap` algorithm.                                                                                                                                                     |
| `ukm`          | OPTIONAL user keying material; ML-KEM imposes no special requirement.                                                                                                                                                                                 |
| `wrap`         | MUST support `id-aes128-wrap` (`2.16.840.1.101.3.4.1.5`, RFC 3394 / RFC 3565) for `ML-KEM-512`, and `id-aes256-wrap` (`2.16.840.1.101.3.4.1.45`) for `ML-KEM-768` and `ML-KEM-1024`.                                                                  |
| `encryptedKey` | Content-encryption or message-authentication key wrapped with the derived KEK.                                                                                                                                                                        |

## 4. Parameter Sets, Security Levels, and Artifact Sizes

Component security levels (Section 2.2, Table 1) and byte sizes (Appendix B, Table 2):

| Parameter Set | OID                      | NIST Category     | Recommended KDF / Wrap      | `ek` (bytes) | `dk` (bytes) | `ct` (bytes) | `ss` (bytes) |
| ------------- | ------------------------ | ----------------- | --------------------------- | ------------ | ------------ | ------------ | ------------ |
| `ML-KEM-512`  | `2.16.840.1.101.3.4.4.1` | Level 1 (128-bit) | HKDF-SHA-256 / AES-128-Wrap | 800          | 1632         | 768          | 32           |
| `ML-KEM-768`  | `2.16.840.1.101.3.4.4.2` | Level 3 (192-bit) | HKDF-SHA-256 / AES-256-Wrap | 1184         | 2400         | 1088         | 32           |
| `ML-KEM-1024` | `2.16.840.1.101.3.4.4.3` | Level 5 (256-bit) | HKDF-SHA-256 / AES-256-Wrap | 1568         | 3168         | 1568         | 32           |

## 5. S/MIME Capabilities (Section 2.4)

In `SMIMECapabilities` attributes, an implementation advertising ML-KEM support MUST place the corresponding ML-KEM OID in `capabilityID`, and the `parameters` field MUST NOT be present.

## 6. Security and IANA Considerations

- **Key Hygiene:** Implementations MUST wipe all ephemeral keys (including KEK, CEK, and MAC/AEAD keys) and intermediate decapsulation values from memory immediately after use.
- **Side-Channel Resistance:** Implementations MUST avoid exposing intermediate values or timing/power side channels during encapsulation and decapsulation.
- **Key Separation:** An ML-KEM key pair SHOULD be used in only a single cryptographic scheme (do not reuse a CMS key pair across unrelated protocols).
- **IANA Registration (Section 5):** IANA assigned decimal `84` (`id-mod-cms-ml-kem-2024`, OID `1.2.840.113549.1.9.16.0.84`) in the SMI Security for S/MIME Module Identifier registry.
