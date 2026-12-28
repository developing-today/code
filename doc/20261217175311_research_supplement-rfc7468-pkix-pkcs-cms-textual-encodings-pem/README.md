# RFC 7468: Textual Encodings of PKIX, PKCS, and CMS Structures (PEM)

- **Track / Cells**: Track B (`B409`, `B410`, `B411`)
- **Batch**: `21513-b309`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc7468/

## Specification Metadata

- **Published**: April 2015 (S. Josefsson, S. Leonard), Standards Track
- **Purpose**: Codifies the de facto Privacy-Enhanced Mail (PEM) textual encoding rules for ASN.1 DER/BER cryptographic objects across PKIX (RFC 5280), PKCS (#7, #8, #10), and CMS (RFC 5652) so generators and parsers interoperate consistently.

## Encapsulation Structure and Multi-Object Files (Sections 2-3)

Each encoded object places Base64-encoded ASN.1 data between matching pre- and post-encapsulation boundary lines:

- `-----BEGIN <label>-----`
- Base64 payload (strict generators wrap at 64 characters per line, consistent with RFC 1421, and emit no blank lines between boundary and Base64; lax parsers MAY accept other line lengths and intervening whitespace).
- `-----END <label>-----`
- **Multiple instances**: A single file MAY contain multiple textual encoding blocks (such as a certificate chain); whether order is significant depends on the consuming protocol or application context.

## Standardized Labels and Generator vs. Parser Rules

| Structure                               | Required Generator Label | Legacy / Parser Notes                                                                                        |
| --------------------------------------- | ------------------------ | ------------------------------------------------------------------------------------------------------------ |
| X.509 Public-Key Certificate (RFC 5280) | `CERTIFICATE`            | BER allowed, DER strongly preferred.                                                                         |
| X.509 CRL (RFC 5280)                    | `X509 CRL`               | Generators MUST NOT emit `CRL`; parsers NOT RECOMMENDED to alias `CRL`.                                      |
| PKCS #10 Certification Request          | `CERTIFICATE REQUEST`    | Parsers MAY accept `NEW CERTIFICATE REQUEST` as equivalent.                                                  |
| PKCS #7 (legacy)                        | `PKCS7`                  | Superseded by CMS; generators MUST NOT emit `CERTIFICATE CHAIN`, and parsers SHOULD NOT alias it to `PKCS7`. |
| CMS `ContentInfo` (RFC 5652)            | `CMS`                    | Preferred over `PKCS7` for new implementations.                                                              |
| PKCS #8 Private Key / OneAsymmetricKey  | `PRIVATE KEY`            | Section 10; encrypted variant uses `ENCRYPTED PRIVATE KEY` (Section 11).                                     |
| SubjectPublicKeyInfo                    | `PUBLIC KEY`             | Section 13; Attribute Certificates use `ATTRIBUTE CERTIFICATE` (Section 12).                                 |

## Security and Canonicalization Considerations (Section 14 & Appendix B)

- **Avoid hashing raw PEM**: Whitespace, line endings, explanatory text outside boundaries, and non-Base64 characters introduce encoding ambiguity and potential side channels.
- **Canonical DER**: Always decode PEM to ASN.1 **DER** before computing fingerprints, cryptographic hashes, or equality checks. DER enforces definite-length encodings so parsers can bound memory allocation up front.
  | Structure | Required Generator Label | Legacy / Parser Notes |
  | --- | --- | --- |
  | X.509 Public-Key Certificate (RFC 5280) | `CERTIFICATE` | BER allowed, DER strongly preferred. |
  | X.509 CRL (RFC 5280) | `X509 CRL` | Generators MUST NOT emit `CRL`; parsers NOT RECOMMENDED to alias `CRL`. |
  | PKCS #10 Certification Request | `CERTIFICATE REQUEST` | Parsers MAY accept `NEW CERTIFICATE REQUEST` as equivalent. |
  | PKCS #7 (legacy) | `PKCS7` | Superseded by CMS; generators MUST NOT emit `CERTIFICATE CHAIN`, and parsers SHOULD NOT alias it to `PKCS7`. |
  | CMS `ContentInfo` (RFC 5652) | `CMS` | Preferred over `PKCS7` for new implementations. |
  | PKCS #8 Private Key / OneAsymmetricKey | `PRIVATE KEY` | Section 10; encrypted variant uses `ENCRYPTED PRIVATE KEY` (Section 11). |
  | SubjectPublicKeyInfo | `PUBLIC KEY` | Section 13; Attribute Certificates use `ATTRIBUTE CERTIFICATE` (Section 12). |
