# Research Supplement: RFC 6066 TLS Extensions (`server_name` SNI, `status_request` OCSP) & TLS 1.3 Updates

- **Batch**: `21513-b147` (`code-producer-seat`)
- **Track / Cells**: Track B (`B193`-`B195`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the core TLS extension definitions in [RFC 6066: Transport Layer Security (TLS) Extensions](https://datatracker.ietf.org/doc/html/rfc6066) -- specifically `server_name` (SNI), `status_request` (OCSP stapling), and `max_fragment_length` -- together with their wire-placement and deprecation updates in [RFC 8446: TLS 1.3 (Section 4.4.2.1)](https://datatracker.ietf.org/doc/html/rfc8446).

## 2. Primary Specification & Grounded Mechanics

### 2.1 RFC 6066 Extension Suite & Alerts

- **Six Defined Extensions**: RFC 6066 (companion to RFC 5246 / TLS 1.2) specifies `server_name`, `max_fragment_length`, `client_certificate_url`, `trusted_ca_keys`, `truncated_hmac`, and `status_request`.
- **Key Extension Alerts**:
  - `unrecognized_name`: sent by servers when no virtual host matches the hostname supplied in `server_name` (SNI).
  - `bad_certificate_status_response`: sent by clients when a server supplies an invalid or unacceptable OCSP response via `status_request`.
  - `certificate_unobtainable` / `bad_certificate_hash_value`: sent by servers when a `client_certificate_url` fetch or hash verification fails.

### 2.2 TLS 1.3 (RFC 8446) Changes to `status_request` & `status_request_v2`

- **OCSP Stapling Placement**:
  - In **TLS 1.2 and below**, a server negotiates `status_request` with an empty extension in `ServerHello` and sends the OCSP payload in a separate `CertificateStatus` handshake message.
  - In **TLS 1.3 (RFC 8446 Section 4.4.2.1)**, the server carries the RFC 6066 `CertificateStatus` structure directly inside a `status_request` extension on the relevant `CertificateEntry` in the `Certificate` message (enabling per-certificate stapling across the chain). Servers may also request client OCSP stapling by sending an empty `status_request` in `CertificateRequest`.
- **`status_request_v2` Deprecation**: RFC 6961 `status_request_v2` is deprecated in TLS 1.3 -- servers **MUST** tolerate its presence in `ClientHello` (for clients also supporting TLS 1.2) but **MUST NOT** act on it or emit it in `EncryptedExtensions`, `CertificateRequest`, or `Certificate`.

## 3. Architecture & Operational Guardrails

| Hazard                                                                  | Root Cause                                                                                                                        | Guardrail                                                                                                                                            |
| ----------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| TLS 1.3 handshake aborts on legacy clients offering `status_request_v2` | Rejecting `ClientHello` containing `status_request_v2` instead of ignoring it in TLS 1.3                                          | Accept and ignore `status_request_v2` in TLS 1.3 `ClientHello`, and never echo it in TLS 1.3 server messages                                         |
| Client rejects stapled OCSP response or fails TLS 1.3 chain stapling    | Treating TLS 1.3 `status_request` as a standalone `CertificateStatus` handshake message instead of a `CertificateEntry` extension | Parse `status_request` extensions per `CertificateEntry` in TLS 1.3 while retaining `CertificateStatus` parsing for TLS 1.2                          |
| Wrong virtual-host certificate served on multi-tenant edge              | Missing `server_name` (SNI) extension or misconfigured default fallback certificate                                               | Require clients to send `server_name` for virtual-hosted endpoints and decide explicitly between default-cert fallback vs. `unrecognized_name` alert |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 6066: Transport Layer Security (TLS) Extensions -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc6066)
- [RFC 8446: The Transport Layer Security (TLS) Protocol Version 1.3 -- IETF Datatracker](https://datatracker.ietf.org/doc/html/rfc8446)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | TLS 1.3 handshake aborts on legacy clients offering `status_request_v2` | Rejecting `ClientHello` containing `status_request_v2` instead of ignoring it in TLS 1.3 | Accept and ignore `status_request_v2` in TLS 1.3 `ClientHello`, and never echo it in TLS 1.3 server messages |
  | Client rejects stapled OCSP response or fails TLS 1.3 chain stapling | Treating TLS 1.3 `status_request` as a standalone `CertificateStatus` handshake message instead of a `CertificateEntry` extension | Parse `status_request` extensions per `CertificateEntry` in TLS 1.3 while retaining `CertificateStatus` parsing for TLS 1.2 |
  | Wrong virtual-host certificate served on multi-tenant edge | Missing `server_name` (SNI) extension or misconfigured default fallback certificate | Require clients to send `server_name` for virtual-hosted endpoints and decide explicitly between default-cert fallback vs. `unrecognized_name` alert |
