# RFC 5652: Cryptographic Message Syntax (CMS)

Refs #21513, #18437, #20785

## Primary Source

- [RFC 5652 (STD 70): Cryptographic Message Syntax (CMS)](https://www.rfc-editor.org/info/rfc5652/)

## Purpose & Encapsulation Model

RFC 5652 (September 2009, R. Housley; STD 70, derived from PKCS #7 v1.5) defines a general, transport-independent ASN.1 encapsulation syntax for digitally signing, digesting, authenticating, or encrypting arbitrary message content.

- **Arbitrary nesting**: One CMS encapsulation envelope can be nested inside another (for example, signing previously encrypted content or encrypting previously signed content).
- **Versioning rule**: Senders MUST emit the lowest syntax version number that supports the features actually used in the generated structure, maximizing interoperability with older implementations.

## Defined Content Types

`ContentInfo` identifies the payload via an OID `contentType` (extensions SHOULD NOT define an ASN.1 `CHOICE` type). RFC 5652 defines six core content types:

1. **`data`**: arbitrary octet strings.
2. **`signed-data`**: content plus zero or more digital signatures (`SignerInfo`).
   - Message digests are computed strictly over the value octets of the encapsulated `OCTET STRING` (excluding ASN.1 tag and length octets).
   - `SignerIdentifier` (`sid`) identifies the verification certificate via either `issuerAndSerialNumber` (`version` MUST be `1`) or `subjectKeyIdentifier` (`version` MUST be `3`).
   - Supports optional `signedAttrs` (covered by the signature) and `unsignedAttrs` (not covered, e.g., countersignatures or timestamps).
3. **`enveloped-data`**: content encrypted with a randomly generated symmetric **content-encryption key (CEK)**, which is then encrypted individually for each recipient (`RecipientInfos` MUST have at least one entry). `encryptedContent` is optional (detached content may be supplied out-of-band), and optional `unprotectedAttrs` are unencrypted.
4. **`digested-data`**: content plus a message digest.
5. **`encrypted-data`**: content encrypted with a key managed outside CMS (no per-recipient key wrapping).
6. **`authenticated-data`**: content protected by a message authentication code (MAC) keyed per recipient.
