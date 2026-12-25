# RFC 2986 -- PKCS #10: Certification Request Syntax Specification Version 1.7

- **Track / Cells**: Track B (`B448`, `B449`, `B450`)
- **Primary Source**: M. Nystrom and B. Kaliski, _RFC 2986: PKCS #10: Certification Request Syntax Specification Version 1.7_ (Informational, November 2000; obsoletes RFC 2314; updated by RFC 5967 for `application/pkcs10`): https://www.rfc-editor.org/info/rfc2986/

## Protocol & ASN.1 Structure

RFC 2986 republishes RSA Laboratories' PKCS #10 v1.7 syntax for Certificate Signing Requests (CSRs) submitted by a subject entity to a Certification Authority (CA) to obtain an X.509 public-key certificate. It underpins automated enrollment protocols including ACME, EST, and SCEP.

### 1. Core ASN.1 Types (Section 4)

A certification request consists of two nested ASN.1 `SEQUENCE` structures encoded with Distinguished Encoding Rules (DER, ITU-T X.690):

1. **`CertificationRequestInfo`**:
   - `version`: `INTEGER { v1(0) }` -- syntax version number (`0` for v1).
   - `subject`: `Name` -- X.501 Distinguished Name (DN) of the entity requesting certification (may be empty if identity is carried in a `subjectAltName` extension request).
   - `subjectPKInfo`: `SubjectPublicKeyInfo` -- algorithm identifier and bit string of the public key to be certified.
   - `attributes`: `[0] Attributes` -- optional context-specific `SET OF Attribute` carrying additional enrollment data (such as PKCS #9 `challengePassword` or `extensionRequest` for requested X.509v3 extensions like SANs and Key Usage).
2. **`CertificationRequest`**:
   - `certificationRequestInfo`: the `CertificationRequestInfo` value above.
   - `signatureAlgorithm`: `AlgorithmIdentifier` -- signature algorithm (and parameters) used by the subject.
   - `signature`: `BIT STRING` -- signature computed over the DER encoding of `certificationRequestInfo` using the subject's private key.

### 2. Construction & Proof-of-Possession Workflow (Section 3 & Section 4.2)

1. The requesting entity constructs `CertificationRequestInfo` with its DN, public key, and optional attributes.
2. The entity DER-encodes `CertificationRequestInfo` into an octet string and signs that octet string with the private key corresponding to `subjectPKInfo`.
3. The entity packages `certificationRequestInfo`, `signatureAlgorithm`, and `signature` into `CertificationRequest`.
4. The CA verifies the signature before issuance, establishing **proof of possession (PoP)** of the private key for signing keys (preventing another party from claiming the subject's public key).

## Security & Implementation Considerations

- **DER canonicalization**: Re-encoding `CertificationRequestInfo` with non-canonical BER instead of strict DER breaks signature verification; verifiers should hash the exact received `certificationRequestInfo` bytes or enforce strict DER parsing.
- **Attribute validation**: CAs must treat requested extensions in `attributes` (such as `extensionRequest`) as untrusted hints and enforce independent domain/identity validation policies before copying extensions into issued certificates.
- **Algorithm hygiene**: Modern deployments should pair PKCS #10 with current signature algorithms (e.g., ECDSA, Ed25519, or RSA-PSS) rather than deprecated hashes (MD5/SHA-1) or legacy padding.
- **Primary Source**: M. Nystrom and B. Kaliski, *RFC 2986: PKCS #10: Certification Request Syntax Specification Version 1.7* (Informational, November 2000; obsoletes RFC 2314; updated by RFC 5967 for `application/pkcs10`): https://www.rfc-editor.org/info/rfc2986/
