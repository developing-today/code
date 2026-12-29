# Track I Research Supplement: CMS CEK Derivation Using HKDF-SHA256 (RFC 9709)

- **Batch**: `21513-b678`
- **Track & Items**: Track I (`I895-I897`)
- **Primary Source**: [RFC 9709: Encryption Key Derivation in the Cryptographic Message Syntax (CMS) Using HKDF with SHA-256](https://www.rfc-editor.org/info/rfc9709/)
- **DOI**: `https://doi.org/10.17487/RFC9709`
- **Metadata**: January 2025, Proposed Standard, LAMPS Working Group (SEC Area), Author: R. Housley
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9709 specifies `CMS_CEK_HKDF_SHA256`, an HKDF-SHA256 key-derivation wrapper for Cryptographic Message Syntax (CMS) `EnvelopedData` (RFC 5652), `EncryptedData` (RFC 5652), and `AuthEnvelopedData` (RFC 5083). It mitigates AEAD-to-CBC algorithm-substitution downgrade attacks (demonstrated by Roth and Strenzke at IETF 118) by cryptographically binding the derived content-encryption key (`CEK'`) to the exact DER-encoded `AlgorithmIdentifier` (both OID and parameters) used to encrypt the content.

## 2. Threat Model: AEAD-to-CBC Downgrade Attack (Section 1)

Without algorithm binding, an attacker can intercept a CMS `AuthEnvelopedData` message encrypted with AES-GCM or AES-CCM (RFC 5084), rewrite its envelope into a crafted `EnvelopedData` message declaring AES-CBC with attacker-chosen guess blocks, and submit it to a victim oracle. If the victim reveals decrypted output, matching blocks leak sensitive structured plaintext. Binding `CEK'` to the unmodified `AlgorithmIdentifier` ensures any tampering with the algorithm OID or parameters (IV/nonce/tag length) derives an unrelated key.

## 3. Key Derivation Construction and OIDs (Sections 2-4, 9)

- **KDF Function (`CMS_CEK_HKDF_SHA256`)**:
  - Uses HKDF (RFC 5869) with SHA-256 (fixed, non-negotiated for simplicity; future changes assign a new OID).
  - `OKM_SIZE = len(IKM)` in octets; raises an error if `OKM_SIZE > 8160`.
  - Fixed ASCII salt: `salt = "The Cryptographic Message Syntax"`.
  - `PRK = HKDF-Extract(salt, IKM)`
  - `OKM = HKDF-Expand(PRK, info, OKM_SIZE)` where `info` is the full DER-encoded `AlgorithmIdentifier` (`0x30` SEQUENCE tag + length + OID + parameters).
- **IANA Allocations**:
  - Algorithm OID `id-alg-cek-hkdf-sha256`: `1.2.840.113549.1.9.16.3.31` (parameters field REQUIRED, type `ContentEncryptionAlgorithmIdentifier`).
  - ASN.1 Module OID `id-mod-CMS-CEK-HKDF-SHA256-2023`: `1.2.840.113549.1.9.16.0.80`.
- **S/MIME Capability Advertisement (Section 4)**: Recipients advertise support via `id-alg-cek-hkdf-sha256` with **absent** parameters (`30 0d 06 0b 2a 86 48 86 f7 0d 01 09 10 03 1f`).

## 4. Processing, Privacy, and Reference Test Vectors (Sections 5-8, Appendix B)

- **Envelope Wrapping (Section 5)**: The originator places `id-alg-cek-hkdf-sha256` in `EncryptedContentInfo.contentEncryptionAlgorithm.algorithm` and embeds the actual cipher's `AlgorithmIdentifier` inside `contentEncryptionAlgorithm.parameters`, then encrypts using `CEK' = CMS_CEK_HKDF_SHA256(CEK, ContentEncryptionAlgorithmIdentifier)`. Stripping the outer OID causes decryption failure without leaking plaintext.
- **Privacy & Operational Notes (Sections 7-8)**: `AuthAttributes` SHOULD NOT carry `message-digest` because an unencrypted plaintext hash enables content tracking. Recipients of encrypted messaging should defend against unsolicited encrypted spam (e.g., sender allowlists) without exposing keys to servers.
- **Appendix B Test Vectors** (`IKM = c702e7d0a9e064b09ba55245fb733cf3`):
  - AES-128-GCM (`301b0609608648016503040106300e040c5c79058ba2f43447639d29e2`) -> `OKM = 2124ffb29fac4e0fbbc7d5d87492bff3`.
  - AES-128-CBC (`301d06096086480165030401020410651f722ffd512c52fe072e507d72b377`) -> `OKM = 9cd102c52f1e19ece8729b35bfeceb50`.

## 5. Engineering Relevance for `developing-today/code`

- **Algorithm-Bound Envelope Keys (`I895`)**: Provides a direct blueprint for preventing cipher-mode downgrade attacks in encrypted document and message envelopes by mixing serialized cipher metadata into HKDF `info`.
- **Deterministic KDF Test Vectors (`I896`)**: Appendix B supplies exact AES-128-GCM and AES-128-CBC test vectors suitable for unit/conformance test tables.
- **Metadata Privacy Hygiene (`I897`)**: Reinforces omitting unencrypted plaintext hashes from authenticated headers to prevent cross-message content correlation.
