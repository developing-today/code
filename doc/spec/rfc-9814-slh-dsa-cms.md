# RFC 9814: Use of the SLH-DSA Signature Algorithm in the Cryptographic Message Syntax (CMS)

## 1. Document Metadata

- **Identifier:** RFC 9814
- **Title:** Use of the SLH-DSA Signature Algorithm in the Cryptographic Message Syntax (CMS)
- **Status:** Proposed Standard (July 2025)
- **Authors:** R. Housley, S. Fluhrer, P. Kampanakis, B. Westerbaan
- **Working Group / Area:** IETF LAMPS, Security (SEC) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9814/
- **Normative Foundations:** NIST FIPS 205 (SLH-DSA), RFC 5652 (CMS), RFC 5280 (X.509), RFC 5958 (Asymmetric Key Packages)

## 2. Scope and Design Choices

RFC 9814 specifies conventions for using the post-quantum Stateless Hash-Based Digital Signature Algorithm (SLH-DSA, FIPS 205) with the CMS `SignedData` content type (RFC 5652).

- **Pure mode with empty context only:** RFC 9814 specifies ONLY SLH-DSA pure mode (`slh_sign`) with an empty context string (`""`). Pre-hash mode (`HashSLH-DSA`) is intentionally omitted because CMS signed attributes already hash the content before signing `DER(SignedAttributes)`.
- **Stateless robustness:** Built from FORS (few-time signatures) and a `d`-layer WOTS+ Merkle hypertree, SLH-DSA avoids the fragile signer-state tracking required by stateful hash-based schemes (LMS/HSS in RFC 8554, XMSS in RFC 8391) and supports up to `2^64` signatures per key pair.

## 3. Algorithm Identifiers and Key Syntax

Base NIST arc: `sigAlgs = 2.16.840.1.101.3.4.3` (`{ nistAlgorithms 3 }`). For all twelve SLH-DSA identifiers, the `AlgorithmIdentifier.parameters` field MUST be absent.

| OID Symbol              | Arc Leaf         | Security Level | Variant      | Required CMS `digestAlgorithm` |
| :---------------------- | :--------------- | :------------- | :----------- | :----------------------------- |
| `id-slh-dsa-sha2-128s`  | `{ sigAlgs 20 }` | 128-bit        | Small, SHA2  | SHA-256                        |
| `id-slh-dsa-sha2-128f`  | `{ sigAlgs 21 }` | 128-bit        | Fast, SHA2   | SHA-256                        |
| `id-slh-dsa-sha2-192s`  | `{ sigAlgs 22 }` | 192-bit        | Small, SHA2  | SHA-512                        |
| `id-slh-dsa-sha2-192f`  | `{ sigAlgs 23 }` | 192-bit        | Fast, SHA2   | SHA-512                        |
| `id-slh-dsa-sha2-256s`  | `{ sigAlgs 24 }` | 256-bit        | Small, SHA2  | SHA-512                        |
| `id-slh-dsa-sha2-256f`  | `{ sigAlgs 25 }` | 256-bit        | Fast, SHA2   | SHA-512                        |
| `id-slh-dsa-shake-128s` | `{ sigAlgs 26 }` | 128-bit        | Small, SHAKE | SHAKE128 (256-bit output)      |
| `id-slh-dsa-shake-128f` | `{ sigAlgs 27 }` | 128-bit        | Fast, SHAKE  | SHAKE128 (256-bit output)      |
| `id-slh-dsa-shake-192s` | `{ sigAlgs 28 }` | 192-bit        | Small, SHAKE | SHAKE256 (512-bit output)      |
| `id-slh-dsa-shake-192f` | `{ sigAlgs 29 }` | 192-bit        | Fast, SHAKE  | SHAKE256 (512-bit output)      |
| `id-slh-dsa-shake-256s` | `{ sigAlgs 30 }` | 256-bit        | Small, SHAKE | SHAKE256 (512-bit output)      |
| `id-slh-dsa-shake-256f` | `{ sigAlgs 31 }` | 256-bit        | Fast, SHAKE  | SHAKE256 (512-bit output)      |

Key encoding and certificate usage rules:

- **Raw key bytes (no extra ASN.1 wrapping):** Public keys (`SLH-DSA-PublicKey`, 32, 48, or 64 octets) go directly into `SubjectPublicKeyInfo`; private keys (`SLH-DSA-PrivateKey`, 64, 96, or 128 octets) go directly into `OneAsymmetricKey.privateKey` (RFC 5958).
- **X.509 Key Usage:** Certificates with an SLH-DSA `SubjectPublicKeyInfo` MAY set `digitalSignature`, `nonRepudiation`, `keyCertSign`, and `cRLSign`, and MUST NOT set any other Key Usage bits.

## 4. CMS SignedData Conventions

- **Signing input:**
  - If signed attributes are absent: `slh_sign(content)`.
  - If signed attributes are present: set `message-digest = Hash(content)` (alongside mandatory `content-type`), then compute `slh_sign(DER(SignedAttributes))`.
- **Streamability & HSM guidance:** Implementers SHOULD include signed attributes so verifiers can stream large payloads in a single pass and HSMs/tokens only sign the compact `DER(SignedAttributes)` block. Signed attributes SHOULD also include `CMSAlgorithmProtection` (RFC 6211) to prevent algorithm-substitution attacks.
- **`digestAlgorithm` rules:** When signed attributes are present, `SignedData.digestAlgorithms` MUST include the hash OID, and its output length MUST be at least twice the SLH-DSA tree hash size (per the table above; parameters SHOULD be absent). When signed attributes are absent, `digestAlgorithm` is not used for pre-hashing (SHOULD match the table, or MAY default to SHA-256 for legacy compatibility).
- **Verification:** Verifiers MUST check that `SignerInfo.signatureAlgorithm` matches the SLH-DSA parameter set of the validating public key.

## 5. Security and IANA Considerations

- **Key generation & limits:** Generate every SLH-DSA key pair independently using a quality CSRNG (RFC 4086); never exceed `2^64` signatures per SLH-DSA tree.
- **Fault attacks:** Verifying a signature before releasing it is NOT an effective fault-attack countermeasure for SLH-DSA; redundant signature computation MAY be used instead (at higher CPU cost), alongside side-channel mitigations where required.
- **IANA:** Assigns decimal `81` (`id-mod-slh-dsa-2024`) for ASN.1 module `SLH-DSA-Module-2024` in the `SMI Security for S/MIME Module Identifier` (`1.2.840.113549.1.9.16.0`) registry.
