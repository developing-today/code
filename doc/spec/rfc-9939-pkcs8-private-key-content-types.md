# RFC 9939: PKCS #8: Private-Key Information Content Types

- **RFC:** [RFC 9939](https://www.rfc-editor.org/info/rfc9939/)
- **Title:** PKCS #8: Private-Key Information Content Types
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LAMPS WG / Security Area (SEC)
- **Published:** February 2026
- **Authors:** J. Mandel (AKAYLA), R. Housley (Vigil Security), S. Turner (sn3rd)
- **DOI:** `10.17487/RFC9939`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9939 defines Cryptographic Message Syntax (CMS, RFC 5652) content types for encapsulating a single `PrivateKeyInfo` structure or a single `EncryptedPrivateKeyInfo` structure as defined in RFC 5958 (which obsoleted RFC 5208). It complements RFC 5958's multi-key `AsymmetricKeyPackage` content type and parallels the standalone media types `application/pkcs8` and `application/pkcs8-encrypted`.

## 2. CMS Content Type Identifiers (Sections 2 - 3)

| Name                       | OID                          | IANA Registry                             | Decimal | Encapsulated ASN.1 Type                   |
| -------------------------- | ---------------------------- | ----------------------------------------- | ------- | ----------------------------------------- |
| `id-ct-privateKeyInfo`     | `1.2.840.113549.1.9.16.1.52` | SMI Security for S/MIME CMS Content Type  | `52`    | `PrivateKeyInfo` (RFC 5958)               |
| `id-ct-encrPrivateKeyInfo` | `1.2.840.113549.1.9.16.1.53` | SMI Security for S/MIME CMS Content Type  | `53`    | `EncryptedPrivateKeyInfo` (RFC 5958)      |
| `id-mod-pkcs8ContentType`  | `1.2.840.113549.1.9.16.0.85` | SMI Security for S/MIME Module Identifier | `85`    | ASN.1 module `PrivateKeyInfoContentTypes` |

## 3. ASN.1 Module Structure

The `PrivateKeyInfoContentTypes` ASN.1 module (`id-mod-pkcs8ContentType`):

- Imports `CONTENT-TYPE` from `CryptographicMessageSyntax-2010` (RFC 5911).
- Imports `PrivateKeyInfo` and `EncryptedPrivateKeyInfo` from `AsymmetricKeyPackageModuleV1` (RFC 5958).
- Binds `ct-privateKeyInfo` (`PrivateKeyInfo`) to `id-ct-privateKeyInfo` and `ct-encrPrivateKeyInfo` (`EncryptedPrivateKeyInfo`) to `id-ct-encrPrivateKeyInfo`.

## 4. Media Type and IANA Considerations (Section 5)

In addition to assigning the three SMI Security for S/MIME OIDs above, IANA updated the `application/cms` media type registration to:

- Register Inner Content Types (ICTs) `privateKeyInfo` and `encrPrivateKeyInfo`.
- Reference RFC 9939 in the `application/cms` Interoperability and Security considerations sections.

## 5. Security Considerations (Section 4)

RFC 9939 directly inherits the security considerations of RFC 5958 (Asymmetric Key Packages). Implementations handling `id-ct-privateKeyInfo` MUST protect unencrypted private key material in transit and at rest (for example, by wrapping it in CMS `EnvelopedData` or `AuthEnvelopedData`), and implementations using `id-ct-encrPrivateKeyInfo` SHOULD select strong, modern password-based or key-wrapping encryption schemes.
