# RFC 9814 Living Specification: Use of SLH-DSA in Cryptographic Message Syntax (CMS)

- **Batch / Track**: `21513-b701` / Track C (`C928-C930`)
- **Primary Source**: [RFC 9814](https://www.rfc-editor.org/info/rfc9814/) -- _Use of the SLH-DSA Signature Algorithm in the Cryptographic Message Syntax (CMS)_ (IETF Standards Track, Proposed Standard, July 2025; R. Housley, S. Fluhrer, P. Kampanakis, B. Westerbaan; LAMPS WG, SEC Area; DOI `10.17487/RFC9814`)
- **Normative Base**: NIST FIPS 205 (SLH-DSA), CMS (RFC 5652 / STD 70), X.509 (RFC 5280), RFC 5958, RFC 6211
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Post-Quantum Rationale

RFC 9814 specifies conventions for using **SLH-DSA** (Stateless Hash-Based Digital Signature Algorithm, FIPS 205) with the CMS `SignedData` content type. Unlike stateful hash-based schemes (HSS/LMS in RFC 8554 or XMSS in RFC 8391), SLH-DSA combines FORS (Forest of Random Subsets) few-time signatures with a multi-layer WOTS+ Merkle hypertree so signers do not need fragile monotonic state tracking, supporting up to `2^64` signatures across 128-, 192-, and 256-bit security levels.

RFC 9814 exclusively specifies **pure mode with an empty context string** (`""`) for CMS `SignedData`; SLH-DSA pre-hash mode is intentionally omitted because CMS `SignedAttributes` already achieves compact hashing over large payloads.

## 2. Algorithm Identifiers, Key Encoding, and `SignerInfo` Rules

All 12 parameter sets sit under `sigAlgs ::= { joint-iso-itu-t(2) country(16) us(840) organization(1) gov(101) csor(3) 4 3 }` (`2.16.840.1.101.3.4.3`), and `AlgorithmIdentifier.parameters` MUST be **absent**:

| Security Level | SHA2 Small / Fast OIDs                         | SHAKE Small / Fast OIDs                         | Paired `digestAlgorithm` (SignedAttrs) |
| -------------- | ---------------------------------------------- | ----------------------------------------------- | -------------------------------------- |
| 128-bit        | `id-slh-dsa-sha2-128s` (`.20`), `128f` (`.21`) | `id-slh-dsa-shake-128s` (`.26`), `128f` (`.27`) | SHA-256 (SHA2) / SHAKE128-256 (SHAKE)  |
| 192-bit        | `id-slh-dsa-sha2-192s` (`.22`), `192f` (`.23`) | `id-slh-dsa-shake-192s` (`.28`), `192f` (`.29`) | SHA-512 (SHA2) / SHAKE256-512 (SHAKE)  |
| 256-bit        | `id-slh-dsa-sha2-256s` (`.24`), `256f` (`.25`) | `id-slh-dsa-shake-256s` (`.30`), `256f` (`.31`) | SHA-512 (SHA2) / SHAKE256-512 (SHAKE)  |

### 2.1 Key Syntax and `SignedData` Conventions

- **Raw Key Octets**: `SLH-DSA-PublicKey ::= OCTET STRING (SIZE (32 | 48 | 64))` and `SLH-DSA-PrivateKey ::= OCTET STRING (SIZE (64 | 96 | 128))` with **no extra ASN.1 wrapping** inside `SubjectPublicKeyInfo` or `OneAsymmetricKey`.
- **Certificate Key Usage**: X.509 `keyUsage` MAY contain `digitalSignature`, `nonRepudiation`, `keyCertSign`, and `cRLSign`, and MUST NOT contain other bits.
- **Signing Branch**:
  - Without signed attributes: `slh_sign(content)` directly (disallows single-pass streaming verification).
  - With signed attributes (**SHOULD** be included for streaming/HSM efficiency): compute `message-digest = Hash(content)` using a hash with output >= 2x the tree hash size, include mandatory `content-type` + `message-digest` and recommended `CMSAlgorithmProtection` (RFC 6211), and compute `slh_sign(DER(SignedAttributes))`.
- **Verification**: Verifiers MUST confirm `SignerInfo.signatureAlgorithm` matches the SLH-DSA parameter set of the validating public key.

## 3. IANA, Security, and Platform Mapping

- **IANA Assignment**: Module OID `81` (`id-mod-slh-dsa-2024`) in _SMI Security for S/MIME Module Identifier_ (`1.2.840.113549.1.9.16.0.81`).
- **Security**: Cap signing operations at `<= 2^64` per hypertree; generate each key pair independently with quality entropy (RFC 4086); note that verify-before-release is ineffective against SLH-DSA fault attacks (replicated signing is required for fault hardening).
- **Mapping to `developing-today/code`**: Provides the exact PQC stateless signature profile for long-lived release bundles, audit receipts, and trust-root signatures in `id-caps` and `id-store`: pure-mode signing over DER-encoded signed attributes (preserving single-pass streaming verification) with explicit parameter-set matching and `CMSAlgorithmProtection`.
