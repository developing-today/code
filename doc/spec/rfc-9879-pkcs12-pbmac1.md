# RFC 9879: Use of Password-Based Message Authentication Code 1 (PBMAC1) in PKCS #12 Syntax

- **RFC:** 9879
- **Title:** Use of Password-Based Message Authentication Code 1 (PBMAC1) in PKCS #12 Syntax
- **Category:** Informational (IETF Stream, LAMPS Working Group / SEC Area)
- **Published:** September 2025
- **Author:** A. Kario
- **Updates:** RFC 7292 (PKCS #12 v1.1), RFC 8018 (PKCS #5 v2.1)
- **Obsoletes:** RFC 9579 (resolves Erratum 7974)
- **DOI:** `10.17487/RFC9879`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9879/>
- **Related Standards:** RFC 7292, RFC 8018, RFC 2104 (HMAC), RFC 3629 (UTF-8), RFC 6194 (SHA-1 Security), RFC 7914 (scrypt), FIPS PUB 180-4 (SHA-2), FIPS PUB 202 (SHA-3)

## 1. Purpose and Delta Since RFC 9579 (Sections 1-2)

PKCS #12 (RFC 7292) originally mandated a PKCS #12-specific password-based KDF for MAC integrity protection. RFC 9879 embeds Password-Based Message Authentication Code 1 (`PBMAC1`, RFC 8018) inside the PKCS #12 `MacData` structure, enabling modern KDFs such as PBKDF2 (RFC 8018) and scrypt (RFC 7914) and supporting regulatory compliance (for example, FIPS environments requiring PBKDF2).

**Key Change Since RFC 9579 (Section 1.1):** Password encoding passed to the PBMAC1 KDF is now explicitly declared as **UTF-8 (`UTF8String`)** rather than `BMPString`, aligning the normative text with the RFC 9579 test vectors and resolving Erratum 7974.

## 2. Embedding PBMAC1 in PKCS #12 `MacData` (Section 4)

For the `MacData` structure inside the PKCS #12 `PFX` object (RFC 7292 Section 4, item #3):

1. `id-PBMAC1` is permitted as the `algorithm` OID of `DigestAlgorithmIdentifier` inside `DigestInfo`. When `algorithm` is `id-PBMAC1`, `parameters` **MUST** be present and conform to `PBMAC1-params`.
2. The `digest` value of `DigestInfo` **MUST** be the output of the PBMAC1 computation over `authSafe` using `PBMAC1-params`.
3. `MacData.macSalt` **MUST** be ignored when PBMAC1 is used; for backward compatibility, encoders **SHOULD NOT** leave it empty.
4. `MacData.iterations` **MUST** be ignored when PBMAC1 is used; for backward compatibility, encoders **SHOULD** set a non-zero positive integer.

## 3. Algorithms, Parameters, and Password Encoding (Sections 5-7)

- **Mandatory Baseline Interoperability (Section 5):** All implementations **MUST** support **PBKDF2** paired with **HMAC-SHA-256** (RFC 2104, FIPS 180-4) for both the integrity MAC and the PBKDF2 PRF. Supporting other SHA-2 HMACs is **RECOMMENDED**; SHA-3 HMACs and `scrypt` (RFC 7914) **MAY** be supported.
- **Explicit `keyLength` Requirement (Section 5):**
  - The KDF output key length **MUST** be explicitly encoded in the KDF parameters and **SHOULD** equal the HMAC output size (e.g., 32 octets for HMAC-SHA-256).
  - For PBKDF2, encoders **MUST** include `keyLength` in `PBKDF2-params`, and decoders **MUST NOT** accept `PBKDF2-params` that omit `keyLength`.
- **Password Encoding (Section 6):** Unlike legacy PKCS #12 / PBES1 (`BMPString` with NULL terminator), all passwords used with PBMAC1 **MUST** be encoded as **UTF-8 (RFC 3629) without a NULL terminator and without a Byte Order Mark (BOM)**.
- **Deprecated Algorithms (Section 7):** Implementations **SHOULD NOT** use PBKDF2 with HMAC-SHA-1, and **MUST NOT** use any message digest function with output size of 160 bits or less.

## 4. IANA & ASN.1 Module (Section 8, Appendix B)

- **IANA Registry:** SMI Security for S/MIME Module Identifier (`1.2.840.113549.1.9.16.0`), Decimal `76`, Description `id-pkcs12-pbmac1-2023`, Reference updated to RFC 9879.
- **ASN.1 Module (`PKCS12-PBMAC1-2023`):** Combines with RFC 7292 Appendix D and RFC 8018 Appendix C to define `PBKDF2-PRFs` (`id-hmacWithSHA1` through `id-hmacWithSHA512-256`), `PBMAC1-params` (`keyDerivationFunc`, `messageAuthScheme`), and `PBKDF2-params` (`salt`, `iterationCount`, `keyLength`, `prf`).

## 5. Security Considerations & Test Vectors (Section 9, Appendix A)

- **Minimum Key Length Defense (Section 9):** Because KDF parameters are not cryptographically authenticated before KDF execution, an attacker could specify a tiny key length (e.g., 1 octet). Implementations **MAY** reject weak KDF parameters and it is **RECOMMENDED** to reject any KDF parameter requesting a key length of **less than 20 octets**.
- **Conformance Test Vectors (Appendix A, password `"1234"`):**
  - `A.1` (**MUST** accept): Valid PKCS #12 with SHA-256 HMAC and SHA-256 PRF.
  - `A.2` (**SHOULD** accept): Valid PKCS #12 with SHA-256 HMAC and SHA-512 PRF.
  - `A.3` (**SHOULD** accept): Valid PKCS #12 with SHA-512 HMAC and SHA-512 PRF.
  - `A.4` (**MUST NOT** accept): Invalid PKCS #12 with tampered iteration count.
  - `A.5` (**MUST NOT** accept): Invalid PKCS #12 with tampered salt.
  - `A.6` (**MUST NOT** accept): Invalid PKCS #12 omitting `PBKDF2-params.keyLength`.
