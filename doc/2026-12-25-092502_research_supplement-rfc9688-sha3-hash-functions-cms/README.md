# Research Supplement: IETF RFC 9688 - Use of the SHA3 One-Way Hash Functions in the Cryptographic Message Syntax (CMS)

- **Batch / Track / Cells**: `21513-b673` | Track G | `G889-G891`
- **Primary Source**: [IETF RFC 9688](https://www.rfc-editor.org/info/rfc9688/) (Proposed Standard, November 2024, DOI `10.17487/RFC9688`)
- **Author / WG**: R. Housley (Vigil Security); LAMPS Working Group, Security Area
- **Related Specifications**: RFC 5652 (CMS), RFC 8702 (SHAKE in CMS), RFC 9629 (CMS KEMRecipientInfo), NIST FIPS 202 (SHA-3), NIST SP 800-185 (KMAC)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Distinction from SHAKE (RFC 8702)

IETF RFC 9688 standardizes the ASN.1 AlgorithmIdentifier conventions for using the four fixed-output NIST FIPS 202 SHA3 one-way hash functions (`SHA3-224`, `SHA3-256`, `SHA3-384`, `SHA3-512`) inside Cryptographic Message Syntax (CMS, RFC 5652) structures: message digests, digital signatures (`RSASSA PKCS#1 v1.5` and `ECDSA`), HMAC message authentication codes, and key derivation functions (`HKDF`, `KMAC128-KDF`/`KMAC256-KDF`, `KDF2`/`KDF3`) supporting `KEMRecipientInfo` (RFC 9629). Unlike RFC 8702, which covers extendable-output functions (`SHAKE128`/`SHAKE256`), RFC 9688 covers fixed-length SHA3 digests and KMAC-based KDFs.

## 2. OID Allocations and Strict `AlgorithmIdentifier` Parameter Rules

A critical interoperability detail in RFC 9688 is whether the ASN.1 `AlgorithmIdentifier.parameters` field MUST be **absent**, **NULL**, or **present**:

| Primitive Family          | OID Arc & Identifiers                                                                       | `parameters` Encoding Rule                                                            |
| ------------------------- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Message Digests           | `hashAlgs` (`2.16.840.1.101.3.4.2`): `id-sha3-224` (7), `-256` (8), `-384` (9), `-512` (10) | **MUST be absent** (never `NULL`)                                                     |
| RSASSA PKCS#1 v1.5 + SHA3 | `sigAlgs` (`2.16.840.1.101.3.4.3`): `id-rsassa-pkcs1-v1-5-with-sha3-*` (13..16)             | **MUST contain `NULL`**                                                               |
| ECDSA + SHA3              | `sigAlgs` (`2.16.840.1.101.3.4.3`): `id-ecdsa-with-sha3-*` (9..12); DER `ECDSA-Sig-Value`   | **MUST be absent** (never `NULL`)                                                     |
| HMAC + SHA3               | `hashAlgs`: `id-hmacWithSHA3-224` (13), `-256` (14), `-384` (15), `-512` (16)               | **MUST be absent** (never `NULL`)                                                     |
| HKDF + SHA3 (IANA new)    | `id-alg` (`1.2.840.113549.1.9.16.3`): `id-alg-hkdf-with-sha3-*` (32..35)                    | **MUST be absent** (never `NULL`)                                                     |
| KMAC128-KDF / KMAC256-KDF | `hashAlgs`: `id-kmac128` (21), `id-kmac256` (22)                                            | **Absent** if customization label `S` is empty; else `Customization ::= OCTET STRING` |
| KDF2 / KDF3 + SHA3        | `x9-44-components`: `id-kdf-kdf2` (1), `id-kdf-kdf3` (2)                                    | **Required**: carries SHA3 digest `AlgorithmIdentifier`                               |

## 3. KMAC-KDF Parameters and IANA Module

For `KMAC128(K, X, L, S)` and `KMAC256(K, X, L, S)` (NIST SP 800-108r1-upd1 / SP 800-185):

- `K`: key-derivation key (e.g., KEM `Decap()` output), length `< 2^2040`.
- `X`: context string (DER-encoded `CMSORIforKEMOtherInfo` when used with RFC 9629).
- `L`: output length in bits (`0 <= L < 2^2040`).
- `S`: optional customization label (e.g., `"KDF"` / `0x4B4446`, length `< 2^2040`), omitted from ASN.1 parameters when empty.

IANA assigned `id-mod-sha3-oids-2023` (`1.2.840.113549.1.9.16.0.78`) for the normative ASN.1 module in Appendix A and OIDs `32..35` under `1.2.840.113549.1.9.16.3` for HKDF-with-SHA3.

## 4. Security and Implementation Relevance

RFC 9688 emphasizes private-key and KDF-key confidentiality, warns that shared symmetric MAC keys among more than two parties break data-origin authentication, mandates high-entropy CSPRNGs (RFC 4086) for ECDSA per-message nonces (`k`), and advocates modular algorithm agility.

### Relevance to `developing-today/code`

- Useful reference for cryptographic envelope codecs and ASN.1/DER conformance fixtures: strict `absent` vs. `NULL` parameter discrimination is a classic source of cross-library signature/KDF verification failures and makes an ideal negative-corpus test invariant.
