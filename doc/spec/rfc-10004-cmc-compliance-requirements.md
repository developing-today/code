# RFC 10004: Certificate Management over CMS (CMC): Compliance Requirements

## Metadata

- **RFC:** 10004
- **Title:** Certificate Management over CMS (CMC): Compliance Requirements
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LAMPS WG / Security Area (SEC)
- **Published:** July 2026
- **DOI:** 10.17487/RFC10004
- **Editors:** J. Mandel (AKAYLA, Inc.), S. Turner (sn3rd)
- **Relations:** Obsoletes RFC 5274 and RFC 6402; companion to RFC 10002 (CMC Structures) and RFC 10003 (CMC Transport Protocols)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10004/

## 1. Scope and Changes Since RFCs 5274 and 6402 (Sections 1, 4)

RFC 10004 defines mandatory and optional compliance requirements for all entities implementing the Certificate Management over CMS (CMC) enrollment protocol across six role profiles: All Entities, Clients, Servers, End-Entities (EEs), Registration Authorities (RAs / LRAs), and Certification Authorities (CAs).

Key updates from RFC 5274 and RFC 6402:

- Merges RFC 6402 updates into the base compliance specification and standardizes terminology on "all entities".
- Adds `RA Identity Proof Witness` and `Response Body` controls to Table 1.
- Replaces SHA-1 with **SHA-256** and HMAC-SHA-1 with **HMAC-SHA-256** across all mandatory algorithm suites.
- Adds mandatory `AuthEnvelopedData` algorithm requirements (AES-GCM with 12-octet nonce and 12-octet ICV).
- Permits servers to offer legacy algorithms for backward compatibility while encouraging transition via CMC requests.

## 2. Requirements for All Entities (Section 5)

- **Message Formats:** All entities MUST support Full PKI Requests, Simple PKI Responses, and Full PKI Responses; servers SHOULD support Simple PKI Requests.
- **Request Syntax:** All entities MUST support CRMF (RFC 4211); servers SHOULD also support PKCS #10 (RFC 2986).
- **Status Reporting:** `extendedFailInfo` in `CMCStatusInfoV2` SHOULD NOT be populated; `failInfo` SHOULD be used instead (if `extendedFailInfo` is used, pair it with an additional `CMCStatusInfoV2` carrying `failInfo` for the same body part).
- **Transport:** All entities MUST implement HTTP transport per RFC 10003; other transports (File, Mail, TCP) MAY be implemented.

### 2.1 Mandatory Cryptographic Algorithms (Section 5.1)

| Operation / Control                    | Mandatory Algorithm(s)                                                | Notes / Conditional Requirements                                           |
| -------------------------------------- | --------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `SignedData` sign & verify             | RSA-SHA256 (RFC 5754)                                                 | Other signature algorithms MAY be supported                                |
| `EnvelopedData` content encryption     | AES (RFC 3565)                                                        | Key transport: RSA (MUST); if key agreement supported: DH (MUST, RFC 2631) |
| `AuthEnvelopedData` content encryption | AES-GCM (RFC 5084)                                                    | MUST support 12-octet nonce and 12-octet ICV; key transport RSA (MUST)     |
| `PasswordRecipientInfo`                | PBKDF2 (RFC 9879) + AES Key Wrap (RFC 3394)                           | MUST be supported whenever `AuthenticatedData` is supported                |
| `Identity Proof V2`                    | `hashAlgId`: SHA-256; `macAlgId`: HMAC-SHA256                         | RFC 10002 Sec 6.2.1                                                        |
| `POP Link Witness V2`                  | `keyGenAlgorithm`: SHA-256 (PBKDF2 MAY); `macAlgorithm`: HMAC-SHA256  | RFC 10002 Sec 6.3.1.1                                                      |
| `Encrypted POP` / `Decrypted POP`      | `witnessAlgID`: SHA-256; `thePOPAlgID`: HMAC-SHA256                   | Required for keys that cannot sign (paired with RFC 10002 Appendix C)      |
| `Publish Trust Anchors`                | `hashAlgorithm`: SHA-256                                              | RFC 10002 Sec 6.15                                                         |
| Diffie-Hellman POP                     | RFC 6955 Sec 4 (MUST for DH-certifying EEs and POP-verifying CAs/RAs) | RFC 6955 Sec 3 MAY (EEs) / SHOULD (CAs/RAs)                                |

### 2.2 CMC Control Attribute Compliance Matrix (Section 5.2, Table 1)

| Control                                                                         | EE                                                 | RA                            | CA                            |
| ------------------------------------------------------------------------------- | -------------------------------------------------- | ----------------------------- | ----------------------------- |
| Extended CMC Status Info (`statusInfoV2`)                                       | MUST                                               | MUST                          | MUST                          |
| CMC Status Info (`statusInfo`)                                                  | SHOULD                                             | SHOULD                        | SHOULD                        |
| Identity Proof Version 2                                                        | MUST                                               | MUST                          | MUST                          |
| Identity Proof                                                                  | SHOULD                                             | SHOULD                        | SHOULD                        |
| Identification                                                                  | MUST                                               | MUST                          | MUST                          |
| POP Link Random                                                                 | MUST                                               | MUST                          | MUST                          |
| POP Link Witness Version 2                                                      | MUST                                               | MUST                          | MUST                          |
| POP Link Witness                                                                | SHOULD                                             | MUST                          | MUST                          |
| Data Return                                                                     | MUST                                               | MUST                          | MUST                          |
| Modify Cert Request (`modCertTemplate`)                                         | N/A                                                | MUST                          | MUST if RA-enabled            |
| Add Extensions                                                                  | N/A                                                | MAY                           | SHOULD if RA-enabled          |
| Transaction ID / Sender Nonce / Recipient Nonce                                 | MUST                                               | MUST                          | MUST                          |
| Encrypted POP / Decrypted POP                                                   | Conditional (key-agreement or non-signing HW keys) | SHOULD if RA POP Witness      | SHOULD                        |
| RA POP Witness (`lraPOPWitness`)                                                | N/A                                                | SHOULD                        | SHOULD if RA-enabled          |
| Get Certificate / Get CRL / Publication Info                                    | OPTIONAL                                           | OPTIONAL                      | OPTIONAL                      |
| Revocation Request                                                              | SHOULD                                             | SHOULD                        | MUST                          |
| Registration Info / Response Information                                        | SHOULD                                             | SHOULD                        | SHOULD                        |
| Query Pending / Confirm Cert. Acceptance                                        | MUST                                               | MUST                          | MUST                          |
| Publish Trust Anchors / Authenticated Data                                      | OPTIONAL (strongly suggested)                      | OPTIONAL (strongly suggested) | OPTIONAL (strongly suggested) |
| Batch Request / Batch Responses / Control Processed / RA Identity Proof Witness | N/A                                                | MUST                          | MUST if RA-enabled            |
| Response Body                                                                   | SHOULD (MUST if RA validates ID or generates keys) | SHOULD (validate consistency) | N/A                           |

### 2.3 CRMF Feature Restrictions (Section 5.3)

- `id-regCtrl-regToken` and `id-regCtrl-authToken` **MUST NOT** be used (use CMC `identification` and `identityProof` instead).
- `id-regCtrl-pkiArchiveOptions` **SHOULD NOT** be supported.
- `id-regCtrl-oldCertID` and `id-regCtrl-protocolEncrKey` are not used (re-issuance and unpublication use `id-cmc-publishCert`, and optional revocation uses `id-cmc-revokeRequest`).

## 3. Role-Specific Requirements (Sections 6-10)

- **Clients & Servers (Sections 6-7):** No additional requirements beyond All Entities.
- **End-Entities (Section 8):** EEs implementing Diffie-Hellman MUST implement either RFC 6955 Sec 4 DH-POP or `id-cmc-encryptedPOP` / `id-cmc-decryptedPOP`.
- **Registration Authorities (Section 9):** RAs SHOULD support delegated POP (requiring `id-cmc-lraPOPWitness`) and MUST implement promotion of `id-aa-cmc-unsignedData` (RFC 10002 Sec 3.2.3).
- **Certification Authorities (Section 10):**
  - MUST perform at least minimal syntax/POP checks on all public keys before issuance, and SHOULD check for known bad keys (small subgroups in DSA/DH per RFC 2785, known bad RSA exponents).
  - MUST enforce POP verification before issuing any certificate; MAY delegate POP to an RA for challenge/response POP, key-escrow POP, or unusual algorithms.
  - SHOULD implement both RFC 6955 Sec 4 DH-POP and `id-cmc-encryptedPOP` / `id-cmc-decryptedPOP`.

## 4. Security and IANA Considerations (Sections 11-12)

Inherits security considerations from RFC 10002 and RFC 10003; implementers must monitor cryptographic algorithm health (RFC 2785, RFC 4270) and verify exact role-profile applicability. RFC 10004 has no IANA actions.
