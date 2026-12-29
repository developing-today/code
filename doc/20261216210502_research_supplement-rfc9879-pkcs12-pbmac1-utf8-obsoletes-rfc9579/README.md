# RFC 9879 (Obsoleting RFC 9579): Use of PBMAC1 in PKCS #12 Syntax

- **Track / Cells**: Track B (`B355`-`B357`)
- **Batch**: `21513-b268`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

**RFC 9879** (_Use of Password-Based Message Authentication Code 1 (PBMAC1) in PKCS #12 Syntax_, Informational, September 2025, A. Kario) amends RFC 7292 (PKCS #12 v1.1) and RFC 8018 (PKCS #5 v2.1) and **obsoletes RFC 9579** (May 2024). It specifies how to embed `PBMAC1` inside a PKCS #12 `PFX` `MacData` structure so PKCS #12 containers can use modern Password-Based Key Derivation Functions such as **PBKDF2** with SHA-2 HMACs instead of the legacy PKCS #12-specific KDF.

This enables regulatory compliance in environments (such as FIPS-validated deployments) where PBKDF2 is required and the legacy PKCS #12 KDF or SHA-1 digests are disallowed.

## Critical Fix Since RFC 9579: Password Encoding (Erratum 7974)

The primary reason RFC 9879 obsoletes RFC 9579 is a password-encoding discrepancy captured in **Erratum 7974**:

- **RFC 9579 (Obsolete)**: Text specified that passwords passed to PBMAC1's KDF must be encoded as `BMPString` (UTF-16BE) with a trailing `NULL` terminator (matching legacy PKCS #12 MACs and PBES1), even though its own Appendix A test vectors actually used `UTF8String` encoding.
- **RFC 9879 (Current)**: Explicitly mandates that all passwords used with `PBMAC1` in PKCS #12 **MUST** be encoded as **UTF-8** (`RFC 3629`) **without a NULL terminator and without a Byte Order Mark (BOM)**, aligning normative prose with the test vectors and modern PBES2/PKCS #5 practice.

## Embedding `PBMAC1` in PKCS #12 `MacData`

RFC 9879 updates Section 4 (item #3) of RFC 7292 for the `MacData` structure inside `PFX`:

1. **`id-PBMAC1` in `DigestAlgorithmIdentifier`**: The `id-PBMAC1` OID is permitted as the algorithm identifier inside `DigestInfo` (carrying the `PBMAC1-params` structure, including the KDF, salt, iteration count, key length, and underlying HMAC algorithm).
2. **Legacy `MacData` Fields Ignored**:
   - The outer `MacData.macSalt` field **MUST be ignored** when `PBMAC1` is used (though for backwards compatibility with legacy parsers, writers **SHOULD NOT** leave it empty).
   - The outer `MacData.iterations` field **MUST be ignored** when `PBMAC1` is used (for backwards compatibility, writers **SHOULD** set a non-zero positive integer).

## Algorithm Requirements and Interoperability Test Vectors

- **Deprecated Digests**: Implementations **SHOULD NOT** use PBKDF2 with HMAC-SHA-1, and **MUST NOT** use any message digest function with an output length of 160 bits or less.
- **ASN.1 Module**: Extends RFC 7292 and RFC 8018 with SHA-2-based HMAC PRFs (`PKCS12-PBMAC1-2023` module pattern).
- **Appendix A Test Vectors** (using password `"1234"`):
  - `A.1` (**MUST** be readable): Valid PKCS #12 with SHA-256 HMAC and SHA-256 PRF.
  - `A.2` (**SHOULD** be readable): Valid PKCS #12 with SHA-256 HMAC and SHA-512 PRF.
  - `A.3` (**SHOULD** be readable): Valid PKCS #12 with SHA-512 HMAC and SHA-512 PRF.
  - `A.4`-`A.6` (**MUST NOT** pass integrity verification): Invalid PKCS #12 files testing incorrect iteration count, incorrect salt, and missing key length.

## Primary Sources

- [RFC 9879: Use of Password-Based Message Authentication Code 1 (PBMAC1) in PKCS #12 Syntax](https://www.rfc-editor.org/info/rfc9879/)
- [RFC 9579 (Obsoleted by RFC 9879)](https://www.rfc-editor.org/info/rfc9579/)
  **RFC 9879** (_Use of Password-Based Message Authentication Code 1 (PBMAC1) in PKCS #12 Syntax_, Informational, September 2025, A. Kario) amends RFC 7292 (PKCS #12 v1.1) and RFC 8018 (PKCS #5 v2.1) and **obsoletes RFC 9579** (May 2024). It specifies how to embed `PBMAC1` inside a PKCS #12 `PFX` `MacData` structure so PKCS #12 containers can use modern Password-Based Key Derivation Functions such as **PBKDF2** with SHA-2 HMACs instead of the legacy PKCS #12-specific KDF.
