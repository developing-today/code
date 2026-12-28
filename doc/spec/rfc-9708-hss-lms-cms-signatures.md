# RFC 9708: Use of the HSS/LMS Hash-Based Signature Algorithm in the Cryptographic Message Syntax (CMS)

## Metadata

- **RFC**: [RFC 9708](https://www.rfc-editor.org/info/rfc9708/)
- **Title**: Use of the HSS/LMS Hash-Based Signature Algorithm in the Cryptographic Message Syntax (CMS)
- **Status**: Proposed Standard (Internet Standards Track)
- **Obsoletes**: RFC 8708
- **Published**: January 2025
- **Author**: R. Housley
- **Working Group**: Limited Additional Mechanisms for PKIX and SMIME (LAMPS), Security Area (SEC)
- **DOI**: `https://doi.org/10.17487/RFC9708`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Changes Since RFC 8708 (Section 1)

RFC 9708 specifies the conventions, Object Identifiers (OIDs), ASN.1 definitions, and `SignerInfo` processing rules for using the stateful, post-quantum-secure **Hierarchical Signature System / Leighton-Micali Signature (HSS/LMS)** hash-based signature algorithm (RFC 8554) with the Cryptographic Message Syntax (CMS, STD 70 / RFC 5652) `SignedData` content type. Because HSS/LMS relies solely on second-preimage-resistant cryptographic hash functions (currently SHA-256 and SHAKE256 parameter sets) rather than factoring or discrete logarithms, it remains secure against cryptographically relevant quantum computers (CRQCs) and is well suited for firmware/software update signing (RFC 4108).

### 1.1 Key Changes from RFC 8708 (Section 1.4)

- **No ASN.1 Wrapping for Public Key**: Updated `pk-HSS-LMS-HashSig` in the ASN.1 module so X.509 `SubjectPublicKeyInfo` carries the raw HSS/LMS public key bytes with no inner ASN.1 `OCTET STRING` wrapping, aligning with X.509 stateful hash-based signature certificates and resolving Errata 7960 and 7963.
- **Expanded Parameter Sets**: Acknowledges additional IANA-registered LMS tree sizes and LM-OTS parameter sets beyond RFC 8554's initial SHA-256 set (including SHAKE256).
- **Clarified X.509 Key Usage**: Explicitly differentiates allowed `keyUsage` bits for CA vs. end-entity certificates.

## 2. HSS / LMS / LM-OTS Wire Structures (Section 2)

All multi-byte integers use big-endian 32-bit encoding `u32str()`; `||` denotes byte concatenation.

- **HSS Signature (`Nspk` = tree levels minus 1, Section 2.1)**:
  - Standalone tree (`Nspk = 0`): `u32str(0) || lms_signature`
  - Multi-level tree: `u32str(Nspk) || signed_public_key[0] || ... || signed_public_key[Nspk-1] || lms_signature`, where each `signed_public_key` is `lms_signature || lms_public_key`.
- **LMS Tree (Section 2.2)**: Defined by tree height `h` (RFC 8554 base values: `5, 10, 15, 20, 25`, yielding `2^h` leaves; additional sets in IANA LMS registry) and hash output length `m` (e.g., `m = 32` for SHA-256).
  - Public Key: `u32str(lms_algorithm_type) || u32str(otstype) || I || T[1]` (where `I` is the private key identifier and `T[1]` is the `m`-byte tree root).
  - Signature: `u32str(q) || ots_signature || u32str(type) || path[0] || ... || path[h-1]` (leaf index `q` + `h` sibling authentication path nodes).
- **LM-OTS One-Time Signature (Section 2.3)**: Defined by `(n, H, w, p, ls)` with RFC 8554 Winternitz widths `w in {1, 2, 4, 8}` and random `n`-byte value `C`:
  - Signature: `u32str(otstype) || C || y[0] || ... || y[p-1]`
- **HSS/LMS Public Key (Section 4)**: `u32str(L) || lms_public_key` (where `L` is the number of tree levels; `L = 1` for a single tree; `lms_public_key` is the topmost tree's public key). Outside an X.509 certificate, it is encoded as an `OCTET STRING`.

## 3. Algorithm Identifiers, Public Keys, and X.509 Key Usage (Sections 3, 4)

- **Signature & Public Key OID**: `id-alg-hss-lms-hashsig` (synonym `id-alg-mts-hashsig`) = `1.2.840.113549.1.9.16.3.17` (`{ iso(1) member-body(2) us(840) rsadsi(113549) pkcs(1) pkcs-9(9) smime(16) alg(3) 17 }`).
- **Parameters Field**: MUST be **absent** (not present and NOT `NULL`) in both `AlgorithmIdentifier` for signatures and `SubjectPublicKeyInfo` for public keys.
- **X.509 `keyUsage` Constraints (Section 4)**:
  - _CA Certificates_: MUST contain at least one of `digitalSignature`, `nonRepudiation`, `keyCertSign`, `cRLSign`, and MUST NOT contain any other values.
  - _End-Entity Certificates_: MUST contain at least one of `digitalSignature`, `nonRepudiation`, `cRLSign`, and MUST NOT contain any other values.
- **ASN.1 Module (Appendix A)**: `MTS-HashSig-2013` (`1.2.840.113549.1.9.16.0.64`) defines `sa-HSS-LMS-HashSig` and `pk-HSS-LMS-HashSig` (with no ASN.1 wrapping on `KEY` and `PARAMS ARE absent`).

## 4. CMS `SignedData` / `SignerInfo` Conventions (Section 5)

Signing depends on whether `signedAttrs` are present:

```text
IF (signed attributes are absent)
  THEN HSS_LMS_Sign(content)
  ELSE message-digest attribute = Hash(content);
       HSS_LMS_Sign(DER(SignedAttributes))
```

When `signedAttrs` are present, they MUST include `content-type` and `message-digest` attributes, and the same hash function SHOULD be used for the content digest and the HSS/LMS tree.

- **`SignerInfo.digestAlgorithm`**: MUST identify the one-way hash function used in the HSS/LMS tree, e.g.:
  - `id-sha256` (`2.16.840.1.101.3.4.2.1`, `NULL` params preferred absent)
  - `id-shake256` (`2.16.840.1.101.3.4.2.12`, per RFC 8692)
- **`SignerInfo.signatureAlgorithm`**: MUST be `id-alg-hss-lms-hashsig` with **absent** parameters.
- **`SignerInfo.signature`**: Contains the single HSS/LMS signature value (`OCTET STRING`), which is self-describing via its embedded counters and typecodes.

## 5. Security and IANA Considerations (Sections 6, 7)

- **Strict State Management**: HSS/LMS is **stateful**; reusing any LM-OTS leaf private key even once catastrophically compromises signature security. Implementations MUST protect private keys and leaf-usage state against failed writes, VM snapshots, and cloning, MUST generate every LMS key pair in the HSS hierarchy independently, and MUST enforce single-use LM-OTS keys.
- **Randomness**: Private key generation and signature randomizer `C` MUST use high-quality cryptographic randomness (BCP 106 / RFC 4086).
- **IANA Updates (Section 7)**: Updated references to RFC 9708 for SMI Security for S/MIME Module Identifier `1.2.840.113549.1.9.16.0.64` and S/MIME Algorithms `1.2.840.113549.1.9.16.3.17`.

## 6. Conformance Checklist

- [ ] Uses OID `1.2.840.113549.1.9.16.3.17` with `AlgorithmIdentifier.parameters` strictly absent (never `NULL`).
- [ ] Encodes X.509 `SubjectPublicKeyInfo` without inner ASN.1 wrapping around `u32str(L) || lms_public_key`.
- [ ] Enforces strict X.509 `keyUsage` allowlists for CA vs. end-entity HSS/LMS certificates.
- [ ] Populates `SignerInfo.digestAlgorithm` with the exact hash function used in the HSS/LMS tree (`id-sha256`, `id-shake256`, etc.).
- [ ] Enforces atomic, crash-safe, clone-resistant tracking of used LM-OTS leaf indices so no leaf key is ever reused.
