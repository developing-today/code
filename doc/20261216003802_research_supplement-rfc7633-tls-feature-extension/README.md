# RFC 7633: X.509v3 Transport Layer Security (TLS) Feature Extension

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track B (`B304`-`B306`)
- **Batch**: `21513-b230` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Threat Model

RFC 7633 (Hallam-Baker; October 2015; Proposed Standard) defines an X.509v3 certificate extension (`TLS Feature`) that lets a certificate declare which TLS protocol extensions a relying party **must** observe during the TLS handshake when that certificate is presented.

- **Primary Use Case (`status_request`, commonly called OCSP Must-Staple)**: Without RFC 7633, an active network attacker presenting a revoked certificate can simply omit the stapled OCSP response; soft-fail clients then accept the revoked certificate. Embedding `status_request` (TLS extension ID `5`) in the certificate's `TLS Feature` extension instructs compliant clients to reject the handshake unless a valid stapled OCSP response is present.

## 2. Syntax and Criticality Guidance

- **Extension Value**: An ASN.1 `SEQUENCE OF INTEGER` listing required TLS extension identifiers (from the IANA TLS ExtensionType registry, e.g., `5` for `status_request`).
- **Non-Critical by Default (Section 4)**: RFC 7633 specifies that the `TLS Feature` extension **SHOULD NOT** be marked critical. Under RFC 5280, clients that do not understand a critical extension must reject the certificate outright, breaking backward compatibility with legacy verifiers.

## 3. Processing Across Roles (Section 4.3)

- **CSR & Certification Authority**: Subscribers request the extension in a PKCS #10 CSR (RFC 2986); the CA copies approved feature identifiers into the issued end-entity (or intermediate) certificate.
- **TLS Server**: Must ensure every advertised feature (e.g., fresh stapled OCSP responses) is continuously available before serving the certificate.
- **TLS Client**: Verifies that every extension listed in the certificate's `TLS Feature` extension was actually negotiated/supplied in the TLS handshake; if not, the client treats the certificate as invalid and aborts the connection.

## 4. Security Boundaries and Operational Risks (Section 5)

- **Not a Cipher-Suite Downgrade Defense (Section 5.3)**: `TLS Feature` does **not** protect against cipher-suite downgrade attacks; those remain the responsibility of TLS handshake integrity checks.
- **Availability / Denial-of-Service Risk (Section 5.2)**: If a server's OCSP responder becomes unreachable and its cached OCSP staple expires, clients enforcing `status_request` will hard-fail connections to a valid certificate. Operators must monitor OCSP staple freshness and pre-fetch well ahead of `nextUpdate` (and note that some public CAs have deprecated OCSP in favor of short-lived certificates and CRLs, making Must-Staple incompatible with OCSP-less issuance).

## 5. Primary Sources

- RFC 7633, X.509v3 Transport Layer Security (TLS) Feature Extension: https://www.rfc-editor.org/info/rfc7633/
