# RFC 9919: The Lightweight OCSP Profile for High-Volume Environments

- **RFC:** [RFC 9919](https://www.rfc-editor.org/info/rfc9919/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** July 2026
- **Authors:** T. Ito, C. Wilson, C. Bonnell, S. Turner
- **Working Group / Area:** Limited Additional Mechanisms for PKIX and SMIME (LAMPS) / Security Area (SEC)
- **Obsoletes:** RFC 5019
- **DOI:** `10.17487/RFC9919`
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b726`, Track Y `Y961-Y963`)

## 1. Scope and Purpose

RFC 9919 defines a lightweight profile of the Online Certificate Status Protocol
(OCSP, RFC 6960) tailored for high-volume Public Key Infrastructure (PKI)
deployments and bandwidth- or CPU-constrained clients. It enables OCSP response
pre-production and distribution, smaller OCSP messages, and network/client
response caching while preserving interoperability with full RFC 6960 peers.

RFC 9919 obsoletes RFC 5019, migrating `CertID` hashing from SHA-1 to SHA-256
and requiring newer responders to identify themselves via `byKey` rather than
`byName`.

## 2. OCSP Message Profile (Section 3)

### 2.1 OCSPRequest Profile (Section 3.1)

- `OCSPRequest.requestList` **MUST** contain exactly one `Request`.
- Conforming clients **MUST** use **SHA-256** (RFC 5754 Section 2.2) to compute
  `CertID.issuerNameHash` and `CertID.issuerKeyHash`. Legacy RFC 5019 clients
  using SHA-1 (RFC 3174) **MUST** transition to SHA-256 as soon as practical.
- Clients **MUST NOT** include `singleRequestExtensions`.
- Clients **SHOULD NOT** include `requestExtensions`; if included, it is
  **RECOMMENDED** to contain only the nonce extension (`id-pkix-ocsp-nonce`).
- Clients **SHOULD NOT** sign `OCSPRequest` messages; responders **MAY** ignore
  request signatures. If unsigned, clients **SHOULD NOT** include
  `requestorName`, and responders **MUST** treat `requestorName` on unsigned
  requests as absent.

### 2.2 OCSPResponse Profile (Section 3.2)

- Responders **MUST** emit DER-encoded `BasicOCSPResponse`
  (`id-pkix-ocsp-basic`); clients **MUST** parse and accept it.
- Responses **SHOULD** contain one `SingleResponse`, but **MAY** include
  additional entries (for example, one SHA-1 `CertID` and one SHA-256 `CertID`
  during transition; responders **SHOULD NOT** distribute SHA-1 `CertID`s once
  no legacy clients require them).
- Responders **SHOULD NOT** include `responseExtensions`; clients **MUST**
  ignore unrecognized non-critical `responseExtensions`.
- Clients **MUST** validate the signature on `OCSPResponse`. Delegate responder
  certificates **MUST** be included in `BasicOCSPResponse.certs`, are
  **RECOMMENDED** to carry `id-pkix-ocsp-nocheck` without AIA or CRLDP
  extensions, and **SHOULD** be short-lived and renewed regularly.
- Newer responders **MUST** use `byKey` in `ResponseData.ResponderID` (legacy
  responders **MAY** use `byName` during migration); clients **MUST** support
  `byKey` and **SHOULD** support `byName`.
- When authoritative revocation records are unavailable (including pre-produced
  responders or purged expired certificates), responders **MUST** return
  `OCSPResponseStatus` = `unauthorized`.
- `nextUpdate` **MUST** be present in all responses. All `GeneralizedTime`
  fields (`thisUpdate`, `nextUpdate`, `producedAt`) **MUST** use GMT/Zulu format
  with seconds (`YYYYMMDDHHMMSSZ`) and **MUST NOT** include fractional seconds.

## 3. Client Behavior and Freshness Validation (Sections 4-5)

- Clients **MUST** support the X.509 AIA extension (RFC 5280) and recognize
  `id-ad-ocsp`. When both AIA (OCSP) and CRLDP are present, clients **SHOULD**
  try OCSP first and **MAY** fall back to CRL on timeout/retry exhaustion.
- Applications **MUST** verify signed-data and certificate-chain signatures
  before initiating OCSP checks, and clients **SHOULD NOT** query status for
  expired certificates.
- Because nonces are optional, clients **MUST** validate freshness using an
  accurate time source:
  - Reject responses missing `nextUpdate`.
  - Verify current GMT time is between `thisUpdate` and `nextUpdate` (reject as
    stale if current time exceeds `nextUpdate`, optionally allowing a small
    configured clock-skew tolerance).
  - Clients sending a nonce **SHOULD NOT** reject a response solely for missing
    the nonce unless they know the responder supports nonces; fall back to
    time-based validation. Clients not sending a nonce **MUST** ignore any
    returned nonce.

## 4. HTTP Transport and Caching Profile (Sections 6-7)

- Responders **MUST** support HTTP (`RFC 9110`, `RFC 9111`).
- Clients **MUST** use HTTP **GET** when the total encoded request URI
  (including scheme, host, delimiters, and URL-encoded base64 `OCSPRequest`) is
  `<= 255` bytes, and **SHOULD** use HTTP **POST** when `> 255` bytes.
- Base64 encoding (RFC 4648 Section 4) for GET **MUST NOT** contain whitespace
  or non-base64 characters and **MUST** be URL-encoded per RFC 3986.
- Authoritative cacheable responses include:
  - `Content-Type: application/ocsp-response`
  - `Date` (HTTP response generation time)
  - `Last-Modified` (matches `thisUpdate`)
  - `Expires` (matches `nextUpdate`)
  - `ETag` (RECOMMENDED: ASCII hex SHA-256 hash of `OCSPResponse`)
  - `Cache-Control: max-age=<n>, public, no-transform, must-revalidate` (where
    `max-age` falls between `thisUpdate` and `nextUpdate`; responder **MUST**
    refresh before `max-age` elapses)
- Responders **MUST NOT** emit `Pragma: no-cache`, `Cache-Control: no-cache`, or
  `Cache-Control: no-store` on authoritative responses, and **SHOULD** emit one
  or more of them on non-authoritative responses.
- Clients **MUST** locally cache validated authoritative responses and **MUST
  NOT** send `no-cache` in requests unless bypassing a proxy that served an
  expired response.
- TLS clients and servers are **RECOMMENDED** to implement TLS OCSP stapling
  (`certificate_status_request` per RFC 9846 Section 4.4.2).

## 5. Security, IANA, and Differences from RFC 5019 (Sections 8-9, Appendix A)

- **Security Considerations (Section 8):** Covers replay attacks (time-sync
  dependency), on-path and impersonation attacks (signature and authorized
  responder validation per RFC 6960 Section 4.2.2.2), DoS amplification from
  unsigned requests (rate-limiting recommended), untrusted HTTP caching headers
  (rely on signed `OCSPResponse` timestamps, never beyond `nextUpdate`), and
  implementation complexity/attack surface of retaining legacy SHA-1 `CertID`
  support.
- **IANA Considerations (Section 9):** None; RFC 9919 defines no IANA actions.
- **Substantive Changes from RFC 5019 (Appendix A):**
  1. Section 3.1.1 requires new OCSP clients to use SHA-256 for `CertID` hashes.
  2. Section 3.2.2 requires new OCSP responders to use `byKey` for `ResponderID`.
  3. Section 6 clarifies base64 strings in GET requests MUST NOT contain
     whitespace or non-base64 characters.
