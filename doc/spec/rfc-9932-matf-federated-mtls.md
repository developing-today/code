# RFC 9932: Mutually Authenticating TLS in the Context of Federations

- **RFC:** 9932
- **Title:** Mutually Authenticating TLS in the Context of Federations
- **Status:** Informational (Independent Submission Stream; not an IETF product or Internet Standard)
- **Published:** April 2026
- **Authors:** S. Halen (The Swedish Internet Foundation), J. Schlyter (Kirei AB)
- **DOI:** `10.17487/RFC9932`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9932/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope & Purpose

RFC 9932 specifies **MATF (Mutually Authenticating TLS in Federations)**, a trust framework and JSON metadata format for machine-to-machine mutual authentication using unmodified **TLS 1.3** (RFC 8446) combined with public key pinning (RFC 7469). MATF is explicitly **not** intended or recommended for interactive web browsers. It was developed to complement SAML-based identity federations in education and public-sector deployments (including Skolfederation Moa, the Swedish National Agency for Education, and Sambruk's EGIL).

## 2. Trust Model & Federation Metadata Repository (Sections 3-4)

- **Federation Operator:** Centrally vets federation members (e.g., guided by eIDAS or eduGAIN governance), validates member-submitted metadata, and publishes an aggregate **Federation Metadata** document.
- **Metadata Validation by Operator:** Before publication, the operator validates schema compliance, uniqueness of `entity_id` across members, uniqueness of client SPKI pin digests across entities (preventing cross-entity impersonation), validity and non-expiration of issuer X.509 certificates, and tag syntax/allowlists.
- **Cryptographic Packaging:** Aggregate Federation Metadata is signed as a **JSON Web Signature (JWS)** per RFC 7515 using JSON Serialization.
  - Recommended signature algorithm: `ES256` (RFC 7518).
  - Required JWS Protected Header parameters: `alg` and `kid`.
- **Trust Anchor Distribution:** The operator's verification key(s) are distributed as a **JWK Set** (RFC 7517), verified out of band via **JWK Thumbprint** (RFC 7638).
- **Mandatory Signature Verification:** Relying peers MUST verify the JWS signature against the configured trust anchor regardless of where the metadata document was retrieved (HTTPS endpoint, mirror, or local file).

## 3. Authentication, Pinning & Rollover (Section 5)

- **Preloaded Pin Store:** Both TLS clients and servers preload SPKI SHA-256 pins from their local verified metadata store and map derived pins to `entity_id`.
- **Self-Signed vs. CA-Chained Certificates:** MATF supports self-signed end-entity certificates validated strictly via SPKI pinning. Where CA certificate chain validation is also enforced by policy, trust anchors are sourced from the entity's `issuers` array in metadata.
- **Failure Handling (Section 5.4):** Any pin mismatch, missing `entity_id` mapping, or failed certificate validation MUST immediately terminate the TLS connection.
- **Certificate Rotation (Section 5.5):** Zero-downtime 4-step rollover:
  1. Add the new SPKI pin alongside the active pin in member metadata.
  2. Wait for the federation metadata propagation period (`cache_ttl` / refresh interval) so all peers ingest both pins.
  3. Switch the TLS endpoint to present the new certificate/key pair.
  4. Remove the old SPKI pin from metadata in a subsequent update.
- **TLS-Terminating Intermediaries (Sections 5.3, 5.6):**
  - The channel between the TLS-terminating proxy/intermediary and the backend application MUST be integrity-protected and endpoint-authenticated.
  - Conveyed peer identity (certificate, SPKI pin, or `entity_id`) MUST be derived solely from the TLS session, never from peer-supplied application data.
  - If conveying identity via HTTP headers, the intermediary MUST strip any inbound peer header carrying the same header name before inserting the authenticated value.

## 4. Metadata Claims & JSON Schema (Section 6, Appendix A)

Schema dialect: JSON Schema Draft 2020-12; metadata schema version `1.0.0`.

| Scope     | Field          | Requirement                             | Type / Constraint                                                           |
| --------- | -------------- | --------------------------------------- | --------------------------------------------------------------------------- |
| Top-level | `iat`          | REQUIRED                                | NumericDate (seconds since Unix epoch)                                      |
| Top-level | `exp`          | REQUIRED                                | NumericDate; peers MUST reject expired metadata regardless of cache         |
| Top-level | `iss`          | REQUIRED                                | URI identifying the Federation Operator                                     |
| Top-level | `version`      | REQUIRED                                | SemVer string matching `^\d+\.\d+\.\d+$`                                    |
| Top-level | `cache_ttl`    | OPTIONAL                                | Non-negative integer (seconds)                                              |
| Top-level | `entities`     | REQUIRED                                | Non-empty array of Entity objects                                           |
| Entity    | `entity_id`    | REQUIRED                                | Unique URI identifying the member entity                                    |
| Entity    | `organization` | OPTIONAL                                | Human-readable organization name                                            |
| Entity    | `issuers`      | REQUIRED                                | Array of `{ "x509certificate": "<PEM wrapped at 64 chars>" }`               |
| Entity    | `servers`      | OPTIONAL                                | Array of Server Endpoint objects                                            |
| Entity    | `clients`      | OPTIONAL                                | Array of Client Endpoint objects                                            |
| Endpoint  | `pins`         | REQUIRED                                | Non-empty array of `{ "alg": "sha256", "digest": "<Base64 SPKI SHA-256>" }` |
| Endpoint  | `base_uri`     | REQUIRED (servers) / OPTIONAL (clients) | Absolute URI                                                                |
| Endpoint  | `description`  | OPTIONAL                                | String description                                                          |
| Endpoint  | `tags`         | OPTIONAL                                | Array of strings matching `^[a-z0-9]{1,64}$`                                |

## 5. Security & IANA Considerations (Sections 9-10)

- **Clock Synchronization (Section 9.5):** Reliable enforcement of `iat`, `exp`, and X.509 validity intervals requires synchronized clocks across all federation participants.
- **Logging Hygiene:** Avoid logging conveyed raw peer certificates or sensitive pin metadata in plaintext application logs where not required for auditing.
- **IANA Considerations:** This document has no IANA actions.

## 6. Conformance Checklist

- [ ] Verify JWS signature (`alg`, `kid`) against out-of-band JWK Thumbprint-verified JWK Set before parsing claims.
- [ ] Reject metadata whenever current synchronized UTC time exceeds `exp`, ignoring stale caches.
- [ ] Enforce client pin uniqueness across `entities` at federation publication time.
- [ ] Immediately abort TLS 1.3 handshakes on pin or issuer mismatch.
- [ ] Strip any client-supplied identity forwarding headers at TLS-terminating intermediaries before setting session-derived values.
