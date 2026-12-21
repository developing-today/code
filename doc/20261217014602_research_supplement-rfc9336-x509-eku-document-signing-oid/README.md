# Research Supplement: RFC 9336 -- X.509 General-Purpose EKU for Document Signing

- **Batch**: `21513-b277`
- **Track / Cells**: Track B (`B367`-`B369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Motivation: Eliminating EKU Overloading and Vendor OIDs

RFC 9336 (December 2022; T. Ito, T. Okubo, and S. Turner) standardizes a general-purpose X.509 Extended Key Usage (EKU) `KeyPurposeId` specifically for **Document Signing**.

Before RFC 9336, publicly trusted PKIs and document-signing applications faced three problematic practices:

1. Using `anyExtendedKeyUsage`, which is widely recognized as bad practice for publicly trusted certificates because it collapses cryptographic purpose separation.
2. Reusing `id-kp-emailProtection` (S/MIME) or `id-kp-codeSigning` for document signing, coupling unrelated ecosystems so policy or cryptographic-agility changes in S/MIME or code signing could unexpectedly break document verification (and vice versa).
3. Appropriating vendor-specific OIDs (such as proprietary Microsoft or Adobe document-signing OIDs) outside the governance of the originating vendor.

## 2. Standardized OID Registration

| Attribute                | Value                                                   |
| ------------------------ | ------------------------------------------------------- |
| KeyPurposeId Name        | `id-kp-documentSigning`                                 |
| Assigned OID             | `1.3.6.1.5.5.7.3.36`                                    |
| IANA Registry            | SMI Security for PKIX Extended Key Purpose (`RFC 7299`) |
| Base Certificate Profile | X.509 v3 Extended Key Usage extension (`RFC 5280`)      |

## 3. Verifier and PKI Deployment Guidelines

- **Purpose-Scoped Verification**: Document-signing verifiers should check that the EKU extension is present in the end-entity certificate and includes `id-kp-documentSigning` (`1.3.6.1.5.5.7.3.36`) rather than accepting `id-kp-emailProtection`, `id-kp-codeSigning`, or `anyExtendedKeyUsage`.
- **Migration Interoperability**: During transition windows where legacy PDF/Office viewers still expect vendor OIDs, CAs and verifiers should plan explicit allowlists and sunset dates for legacy OIDs while defaulting newly issued document-signing certificates to `1.3.6.1.5.5.7.3.36`.
- **Key Usage Pairing**: Pair the EKU extension with appropriate X.509 `keyUsage` bits (`digitalSignature` and, where required by policy, `contentCommitment` / `nonRepudiation`).

## 4. Primary Sources

- [RFC 9336: X.509 Certificate General-Purpose Extended Key Usage (EKU) for Document Signing](https://www.rfc-editor.org/info/rfc9336/)
- [DigiCert: New RFC 9336 for Document Signing](https://www.digicert.com/blog/new-rfc-9336-for-document-signing)
