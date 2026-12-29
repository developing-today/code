# RFC 9909: Internet X.509 PKI -- Algorithm Identifiers for SLH-DSA

- **Status:** Proposed Standard (December 2025)
- **Category:** Standards Track (IETF LAMPS Working Group, Security Area)
- **Authors:** K. Bashiri, S. Fluhrer, S. Gazdag, D. Van Geest, S. Kousidis
- **DOI:** `10.17487/RFC9909`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9909/
- **References:** NIST FIPS 205, RFC 5280, RFC 5958, RFC 9814
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9909 specifies Internet X.509 Public Key Infrastructure (PKIX) conventions for using the Stateless Hash-Based Digital Signature Algorithm (SLH-DSA), standardized in NIST FIPS 205, in X.509 certificates, Certificate Revocation Lists (CRLs), `SubjectPublicKeyInfo`, and `OneAsymmetricKey` (RFC 5958) private key containers.

SLH-DSA provides post-quantum signature security relying solely on hash function properties. RFC 9909 explicitly notes that FIPS 205 SLH-DSA is **not** interoperable with pre-standard SPHINCS+ submissions, and specifies only the empty context string (`ctx = ""`) for PKIX signatures.

## 2. Algorithm Identifiers and OID Registry (`nistAlgorithms 3`)

All 24 algorithm OIDs reside under `sigAlgs` (`2.16.840.1.101.3.4.3`), split into 12 **Pure SLH-DSA** identifiers (imported from RFC 9814) and 12 **HashSLH-DSA** pre-hash identifiers:

| Family | Variant         | Pure OID Suffix (`...3.4.3.X`) | HashSLH-DSA Pre-Hash | HashSLH-DSA OID Suffix (`...3.4.3.X`) |
| ------ | --------------- | ------------------------------ | -------------------- | ------------------------------------- |
| SHA2   | `128s` / `128f` | `20` / `21`                    | SHA-256              | `35` / `36`                           |
| SHA2   | `192s` / `192f` | `22` / `23`                    | SHA-512              | `37` / `38`                           |
| SHA2   | `256s` / `256f` | `24` / `25`                    | SHA-512              | `39` / `40`                           |
| SHAKE  | `128s` / `128f` | `26` / `27`                    | SHAKE128 (256-bit)   | `41` / `42`                           |
| SHAKE  | `192s` / `192f` | `28` / `29`                    | SHAKE256 (512-bit)   | `43` / `44`                           |
| SHAKE  | `256s` / `256f` | `30` / `31`                    | SHAKE256 (512-bit)   | `45` / `46`                           |

- **Parameters Rule:** `AlgorithmIdentifier.parameters` MUST be **absent** (not `NULL`) for all 24 OIDs.
- **Mode Separation:** Keys generated for Pure SLH-DSA and HashSLH-DSA MUST NOT be mixed across modes.
- **IANA PKIX Module OID (Section 10):** `id-mod-x509-slh-dsa-2025` is assigned OID `1.3.6.1.5.5.7.0.120`.

## 3. Parameter Set Sizes (Table 1 & Appendix B)

| Parameter Set   | NIST Security Level | Public Key (bytes) | Private Key (bytes) | Signature (`s` small / `f` fast, bytes) |
| --------------- | ------------------- | ------------------ | ------------------- | --------------------------------------- |
| `128s` / `128f` | Level 1             | 32                 | 64                  | 7856 / 17088                            |
| `192s` / `192f` | Level 3             | 48                 | 96                  | 16224 / 35664                           |
| `256s` / `256f` | Level 5             | 64                 | 128                 | 29792 / 49856                           |

## 4. Wire Encodings and Key Usage (Sections 4--7)

RFC 9909 prohibits extra ASN.1 wrapping inside the encapsulating bit/octet strings:

- **Signature (`BIT STRING`):** Raw FIPS 205 signature bytes `R || SIG_FORS || SIG_HT` with zero unused bits.
- **Public Key (`SubjectPublicKeyInfo.subjectPublicKey` `BIT STRING`):** Raw `PK.seed || PK.root` (`2 * n` bytes) with zero unused bits.
- **Private Key (`OneAsymmetricKey.privateKey` `OCTET STRING` per RFC 5958):** Raw `SK.seed || SK.prf || PK.seed || PK.root` (`4 * n` bytes).
- **Certificate `keyUsage` Extension (Section 6):** When `keyUsage` is present, at least one of `digitalSignature`, `nonRepudiation`, `keyCertSign`, or `cRLSign` MUST be asserted. `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, and `decipherOnly` MUST NOT be set.

## 5. Operational and Security Considerations (Sections 8--9)

- **Non-Streaming Verification:** Because the signature randomizer `R` is carried inside the signature and must be mixed into the message hash before processing `M'`, Pure SLH-DSA verification cannot stream the message in a single pass prior to receiving the signature. HashSLH-DSA mitigates memory pressure on HSMs and verifiers handling large CRLs or certificates with extensive SAN lists.
- **Signing Limit:** A single SLH-DSA private key MUST NOT produce more than `2^64` signatures.
- **Fault-Attack Mitigation:** Verifying a newly produced signature before release is ineffective against certain SLH-DSA fault attacks; implementations protecting against fault injection SHOULD use redundant signing or hardware countermeasures.

## 6. Implementation Checklist for `developing-today/code`

1. Register all 24 `2.16.840.1.101.3.4.3.{20..31,35..46}` OIDs and enforce absent `AlgorithmIdentifier.parameters`.
2. Enforce exact byte lengths (`32/48/64` B public, `64/96/128` B private, `7856..49856` B signatures) with raw encoding (no nested ASN.1).
3. Enforce strict mode separation between Pure SLH-DSA and HashSLH-DSA keys, and validate X.509 `keyUsage` bits per Section 6.
4. Ensure TLS/PKI buffers accommodate signatures up to 49,856 bytes (`256f`) without truncation.
