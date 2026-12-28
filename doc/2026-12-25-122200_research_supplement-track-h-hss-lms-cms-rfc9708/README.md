# Track H Research Supplement: HSS/LMS Hash-Based Signatures in CMS (RFC 9708)

- **Batch**: `21513-b678`
- **Track & Items**: Track H (`H895-H897`)
- **Primary Source**: [RFC 9708: Use of the HSS/LMS Hash-Based Signature Algorithm in the Cryptographic Message Syntax (CMS)](https://www.rfc-editor.org/info/rfc9708/)
- **DOI**: `https://doi.org/10.17487/RFC9708`
- **Metadata**: January 2025, Proposed Standard (obsoletes RFC 8708), LAMPS Working Group (SEC Area), Author: R. Housley
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9708 specifies conventions, ASN.1 object identifiers, public key syntax, and X.509 certificate key-usage constraints for using the post-quantum Hierarchical Signature System / Leighton-Micali Signature (HSS/LMS, RFC 8554) stateful hash-based signature scheme in Cryptographic Message Syntax (CMS, RFC 5652) `SignedData`. Unlike RSA, DSA, ECDSA, and EdDSA, HSS/LMS relies solely on a second-preimage-resistant cryptographic hash function (parameter sets defined for SHA-256 and SHAKE256) and is targeted at high-assurance applications such as firmware and software update signing (RFC 4108).

## 2. Key Changes Since RFC 8708 (Section 1.4)

- **No ASN.1 Wrapping for Certificate Public Keys**: Updated `pk-HSS-LMS-HashSig` in the `MTS-HashSig-2013` ASN.1 module to specify no extra ASN.1 wrapping for the public key inside X.509 `SubjectPublicKeyInfo`, resolving RFC 8708 Errata 7960 and 7963 and aligning with `draft-ietf-lamps-x509-shbs`.
- **Expanded Parameter Registries**: Reflects additional registered LMS tree heights and LM-OTS parameter sets in the IANA Leighton-Micali Signatures (LMS) registry beyond the original RFC 8554 baseline (`h=5, 10, 15, 20, 25`, `m=32`, `w=1, 2, 4, 8`).
- **Explicit X.509 Key Usage Rules**: Tightens allowed `keyUsage` bits for both CA and end-entity X.509 certificates carrying HSS/LMS keys.

## 3. Algorithm Identifiers, Public Keys, and CMS Conventions (Sections 2-5)

- **OID and Parameters**:
  - `id-alg-hss-lms-hashsig` (alias `id-alg-mts-hashsig`): `1.2.840.113549.1.9.16.3.17` (`id-smime alg 17`).
  - The `AlgorithmIdentifier.parameters` field MUST be **absent** (not `NULL`).
- **Public Key Format**: Outside a certificate, encoded as an `OCTET STRING` of `u32str(L) || lms_public_key` where `L` is the number of tree levels (`L=1` for a single LMS tree) and `lms_public_key = u32str(lms_algorithm_type) || u32str(otstype) || I || T[1]`.
- **X.509 Key Usage Constraints (Section 4)**:
  - CA certificates MUST contain at least one of `digitalSignature`, `nonRepudiation`, `keyCertSign`, `cRLSign` and MUST NOT contain other values.
  - End-entity certificates MUST contain at least one of `digitalSignature`, `nonRepudiation`, or `cRLSign` and MUST NOT contain other values.
- **CMS `SignerInfo` Rules (Section 5)**:
  - `digestAlgorithm` MUST carry the one-way hash function used in the HSS/LMS tree (e.g., `id-sha256` or `id-shake256`).
  - `signatureAlgorithm` MUST be `id-alg-hss-lms-hashsig` with absent parameters.
  - If `SignedAttributes` are absent, sign `content` directly; if present (requiring `content-type` and `message-digest`), hash `content` with the tree hash function and sign `DER(SignedAttributes)`.

## 4. Stateful Key Security Requirements (Section 6)

- **Strict One-Time Leaf Tracking**: Every LM-OTS private key MUST be used at most once. Loss of leaf-state integrity due to failed non-volatile writes, VM snapshotting, or cloning allows signature forgery.
- **Independent Key Generation & Entropy**: Each LMS key pair in an HSS hierarchy MUST be generated independently using high-quality randomness (BCP 106 / RFC 4086).

## 5. Engineering Relevance for `developing-today/code`

- **Post-Quantum Release Signing (`H895`)**: Provides a standardized, compact-public-key format for signing binary/Wasm release bundles where verification cost must remain minimal.
- **ASN.1 / X.509 Interop (`H896`)**: Prevents double-wrapped `OCTET STRING` bugs by enforcing the RFC 9708 un-wrapped `SubjectPublicKeyInfo` rule and strict `AlgorithmIdentifier` absent-parameters validation.
- **Stateful Signer Safety (`H897`)**: Reinforces hardware-backed or monotonic-counter persistence for stateful hash-based keys so VM snapshots never reuse an LM-OTS leaf.
