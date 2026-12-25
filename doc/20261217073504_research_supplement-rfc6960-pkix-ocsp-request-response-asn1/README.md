# Research Supplement: RFC 6960 -- PKIX Online Certificate Status Protocol (OCSP)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b288` / `code-producer-seat` / Track B (`B382`-`B384`)
- **Primary Source**: [RFC 6960: X.509 Internet Public Key Infrastructure Online Certificate Status Protocol - OCSP](https://www.rfc-editor.org/info/rfc6960/)

## 1. Request Structure (`OCSPRequest` and `CertID`)

RFC 6960 (June 2013) defines the Online Certificate Status Protocol for querying timely X.509 certificate revocation status as an alternative or supplement to periodic CRLs:

- **`OCSPRequest`**: Contains `tbsRequest` with an optional `requestorName`, a `requestList` of one or more single-certificate status queries (`reqCert`), and optional `requestExtensions`.
- **`CertID` Construction**: Identifies each target certificate by its issuer name hash, **`issuerKeyHash`** (computed over the value of the issuer's subject public key field **excluding tag and length**), hash algorithm, and target certificate `serialNumber`.
- **Optional Request Signing**: A requestor MAY sign `tbsRequest`; when signed, `requestorName` SHALL be populated.
- **Extension Handling**: Unrecognized non-critical extensions MUST be ignored; unrecognized critical extensions cannot be ignored. Clients MAY signal supported response types via `id-pkix-ocsp-response` (`AcceptableResponses`) in `requestExtensions`.

## 2. Response Validation, Time Semantics, and Responder Trust

All OCSP servers and clients MUST support the basic response type (`BasicOCSPResponse`), and every definitive response SHALL be digitally signed (responders validate that requests are well-formed, serviced, and complete, returning an error response otherwise):

- **Four `GeneralizedTime` Fields (Sections 2.4 and 4.2.2.1)**:
  - `thisUpdate`: Time at which the status being indicated is known to be correct.
  - `nextUpdate`: Time at or before which newer status information will be available.
  - `producedAt`: Time at which the OCSP responder signed the response.
  - `revocationTime`: Time at which the certificate was revoked or placed on hold.
- **Pre-Production (Section 2.5)**: Responders MAY pre-produce signed responses for a specified validity window to reduce online signing load and support CDN/stapling caching.
- **Delegated Responder Trust and `id-pkix-ocsp-nocheck` (Section 4.2.2.2)**: An authorized responder's certificate MUST be issued directly by the cognizant CA. To prevent infinite revocation-check recursion on the responder's own certificate, the CA may include the non-critical `id-pkix-ocsp-nocheck` extension (value `NULL`), signaling that clients may trust the responder for the lifetime of its certificate without checking its revocation status.
- **CA Key Compromise (Section 2.7)**: If an OCSP responder knows a CA's private key has been compromised, it MAY return `revoked` for all certificates issued by that CA.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the RFC Editor URL resolves and matches the RFC 6960 sections cited above.
