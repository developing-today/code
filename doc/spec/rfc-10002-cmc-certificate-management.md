# RFC 10002: Certificate Management over CMS (CMC)

## Metadata

- **RFC:** 10002
- **Title:** Certificate Management over CMS (CMC)
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** LAMPS WG / Security Area (SEC)
- **Published:** July 2026
- **DOI:** 10.17487/RFC10002
- **Editors:** J. Mandel (AKAYLA), S. Turner (sn3rd)
- **Relations:** Obsoletes RFC 5272 and RFC 6402; companion to RFC 10003 (Transport) and RFC 10004 (Compliance)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10002/

## 1. Scope and Evolution from RFC 6402 (Section 1.5)

RFC 10002 consolidates the Certificate Management over CMS (CMC) protocol by merging RFC 5272, RFC 6402, and 13 published errata, while modernizing cryptographic algorithms and post-quantum key establishment support:

- Adds `maca-hMAC-SHA256` to `POPAlgs` and `mda-sha256` to `WitnessAlgs`.
- Updates Encrypted POP and Decrypted POP challenge-response flows to use HMAC-SHA256.
- Adds CMS `AuthEnvelopedData` (RFC 5083) support alongside `EnvelopedData` for authenticated message encryption.
- Adds a direct Proof-of-Possession (POP) example for Key Encapsulation Mechanism (KEM) certificates using `KEMRecipientInfo` (RFC 9629) paired with `id-alg-noSignature` (requiring `subjectKeyIdentifier`).
- Publishes updated 2025 ASN.1 modules: `id-mod-enrollMsgSyntax-2025` (`124`) and `id-mod-pbkdf2-prfs-2025` (`125`).

## 2. Message Types and Envelopes (Sections 2-5)

### 2.1 Simple vs. Full PKI Messages

| Message Type        | Outer Envelope                          | Inner Payload                         | Notes                                                          |
| ------------------- | --------------------------------------- | ------------------------------------- | -------------------------------------------------------------- |
| Simple PKI Request  | Raw PKCS #10 (`CertificationRequest`)   | Subject + public key                  | No Proof-of-Identity (POI); cannot perform encryption-only POP |
| Simple PKI Response | CMS `SignedData` (`certs-only`)         | Certificates/CRLs only                | `encapContentInfo.eContent` omitted; `signerInfos` empty       |
| Full PKI Request    | CMS `SignedData` or `AuthenticatedData` | `id-cct-PKIData` (`id-pkix 12 2`)     | Supports controls, batching, RA wrapping, and full POP/POI     |
| Full PKI Response   | CMS `SignedData` or `AuthenticatedData` | `id-cct-PKIResponse` (`id-pkix 12 3`) | Carries `controlSequence`, `cmsSequence`, `otherMsgSequence`   |

### 2.2 `PKIData` Structure and `BodyPartID`

`PKIData` contains four sequences: `controlSequence`, `reqSequence` (`tcr` for PKCS #10, `crm` for CRMF, `orm` for Other), `cmsSequence`, and `otherMsgSequence`.

- Every item is addressed by a `BodyPartID` (`0..4294967295`), where `0` is reserved for the enclosing `PKIData` itself.
- Unsigned RA-removable attributes use `id-aa-cmc-unsignedData` (`id-aa 34`).

### 2.3 CRMF Restrictions (Section 3.2.1.2.2)

When carrying CRMF (`crm`) requests inside CMC:

- `subject` (which MAY be NULL) and `publicKey` MUST be defined in `CertTemplate`.
- CMC control attributes override any conflicting CRMF controls.
- CRMF `regInfo`, indirect POP (`encrCert`), and `POPOSigningKeyInput` MUST NOT be used.

### 2.4 Encryption Wrapping (Section 5)

To shroud enrollment traffic, `EnvelopedData` or `AuthEnvelopedData` wraps `id-SignedData` directly, optionally enclosed in an additional outer `SignedData` layer.

## 3. CMC Control Attributes (Section 6, Table 1)

All controls reside under `id-cmc` (`id-pkix 7`). RFC 10002 defines 32 controls plus `at-cmc-changeSubjectName` (`id-cmc 36`, Section 7.1):

| Arc Suffix | Control Name                                          | Primary Role                                                                                                                                              |
| ---------- | ----------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1, 25      | `statusInfo`, `statusInfoV2`                          | Request/response status (`CMCStatus`: `0=success, 2=failed, 3=pending, 4=noSupport, 5=confirmRequired, 6=popRequired, 7=partial`; `CMCFailInfo`: `0..13`) |
| 2          | `identification`                                      | Shared-secret / user identity string                                                                                                                      |
| 3, 34      | `identityProof`, `identityProofV2`                    | Shared-secret Proof-of-Identity (V2 adds algorithm agility)                                                                                               |
| 4          | `dataReturn`                                          | Opaque client state echoed back in response                                                                                                               |
| 5, 6, 7    | `transactionId`, `senderNonce`, `recipientNonce`      | Transaction correlation and replay protection                                                                                                             |
| 8, 31      | `addExtensions` (deprecated), `modCertTemplate`       | RA/CA certificate template modification (`modCertTemplate` replaces `addExtensions`)                                                                      |
| 9, 10      | `encryptedPOP`, `decryptedPOP`                        | Direct challenge-response POP for encryption and KEM keys (HMAC-SHA256)                                                                                   |
| 11         | `lraPOPWitness`                                       | Local RA attestation that POP was verified                                                                                                                |
| 15, 16     | `getCert`, `getCRL`                                   | Certificate and CRL retrieval                                                                                                                             |
| 17         | `revokeRequest`                                       | Authenticated certificate revocation request                                                                                                              |
| 18, 19     | `regInfo`, `responseInfo`                             | Out-of-band registration and response metadata                                                                                                            |
| 21         | `queryPending`                                        | Poll status of a pending enrollment transaction                                                                                                           |
| 22, 23, 33 | `popLinkRandom`, `popLinkWitness`, `popLinkWitnessV2` | Cryptographic binding between outer CMS signature and inner CSR                                                                                           |
| 24         | `confirmCertAcceptance`                               | Client confirmation of issued certificate receipt                                                                                                         |
| 26         | `trustedAnchors`                                      | Trust-anchor distribution (MUST implement SHA-256)                                                                                                        |
| 27         | `authData`                                            | Pre-shared key / MAC authentication metadata                                                                                                              |
| 28, 29     | `batchRequests`, `batchResponses`                     | Correlated multi-request / multi-response batching                                                                                                        |
| 30         | `publishCert`                                         | Request publication of issued certificate                                                                                                                 |
| 32         | `controlProcessed`                                    | Records which controls an RA/CA already handled                                                                                                           |
| 35         | `raIdentityWitness`                                   | RA identity witness (`PKIData` only)                                                                                                                      |
| 37         | `responseBody`                                        | Structured response body reference (`PKIResponse` only)                                                                                                   |

## 4. RA Processing, EKUs, SIA, and Security (Sections 8-11)

- **CSR Immutability:** Registration Authorities (RAs) MUST NOT alter a client's signed CSR, because modification invalidates Proof-of-Possession; RAs use `modCertTemplate` (`id-cmc 31`) instead.
- **Extended Key Usages (EKUs):** `id-kp-cmcCA` (`id-kp 27`), `id-kp-cmcRA` (`id-kp 28`), and `id-kp-cmcArchive` (`id-kp 29`).
- **Subject Information Access (SIA):** `id-ad-cmc` (`id-ad 12`), with default TCP transport port `5318`.
- **Security Hardening:** Implementations MUST guard against trust-anchor slamming via `trustedAnchors`, prefer `SignedData` over `AuthenticatedData` when non-repudiation or multi-hop RA verification is needed, explicitly authorize RAs via `id-kp-cmcRA`, and enforce attribute validation to mitigate ForgedAttributes (Str23) attacks.
