# RFC 9608: No Revocation Available for X.509 Public Key Certificates (`id-ce-noRevAvail`)

- **Track / Cells**: Track B (`B352`-`B354`)
- **Batch**: `21513-b266`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

RFC 9608 (_No Revocation Available for X.509 Public Key Certificates_, Standards Track, June 2024, R. Housley) updates RFC 5280 to define the `id-ce-noRevAvail` X.509 v3 certificate extension. Originally specified in ITU-T X.509 for attribute certificates, RFC 9608 formally profiles `noRevAvail` for end-entity public key certificates where the issuing Certification Authority (CA) will never publish revocation status information.

## Extension Syntax and Profile Requirements

- **Object Identifier (OID)**: `id-ce-noRevAvail OBJECT IDENTIFIER ::= { id-ce 56 }` (`2.5.29.56`).
- **ASN.1 Value Syntax**: `NULL` (DER-encoded as the two octets `05 00`).
- **Criticality**: MUST be marked **non-critical** (`critical = FALSE`). Relying parties that do not recognize the extension can still process the certificate according to local revocation policy.
- **End-Entity Only**: The `noRevAvail` extension **MUST NOT** appear in CA certificates.
- **Mutually Exclusive Revocation Pointers**: A certificate carrying `noRevAvail` **MUST NOT** include:
  - CRL Distribution Points (`id-ce-cRLDistributionPoints`)
  - Freshest CRL (`id-ce-freshestCRL`)
  - Authority Information Access (`id-pe-authorityInfoAccess`) entries with access method `id-ad-ocsp`

## Updates to RFC 5280 Path Validation

RFC 9608 updates Section 6.1.3, Step (a)(3) of RFC 5280 (_Basic Certificate Processing_):

- During certification path validation, a relying party skips revocation checking for a certificate if it contains either the `noRevAvail` extension (RFC 9608) or the `id-pkix-ocsp-nocheck` extension (RFC 6960).
- **Distinction from `ocsp-nocheck`**: RFC 9608 explicitly notes that `noRevAvail` is **not** a substitute for `id-pkix-ocsp-nocheck` on delegated OCSP responder certificates; OCSP responders continue to follow RFC 6960 semantics.
- Relying parties remain free to enforce local policy (for example, rejecting certificates with `noRevAvail` whose validity period exceeds a maximum acceptable lifetime).

## Primary Operational Use Cases

1. **Short-Lived Certificates (e.g., ACME Automated Issuance)**: When a certificate's total lifetime is shorter than the propagation latency of CRLs or OCSP responses, operating revocation infrastructure provides no meaningful security benefit while adding latency, availability risk, and privacy leakage. Signaling `noRevAvail` lets CAs omit revocation infrastructure cleanly and lets verifiers avoid futile or soft-fail status lookups.
2. **Immutable Factory-Installed Device Identity Certificates (e.g., IEEE 802.1AR IDevID)**: Hardware devices provisioned at manufacturing time with long-lived, non-updatable identity certificates often have no CA-operated revocation service over the device's multi-decade lifecycle. `noRevAvail` makes that operational reality explicit in the certificate itself.

## Security and Implementation Considerations

- **Validity Window Discipline**: For short-lived certificates using `noRevAvail`, security relies entirely on keeping the `notAfter - notBefore` window tight and automating renewal (such as via ACME profiles).
- **Verifier Policy Guardrails**: Verifiers supporting `noRevAvail` should pair revocation-skip logic with maximum-lifetime or profile checks where appropriate, ensuring a compromised long-lived web certificate cannot bypass revocation checks simply by asserting `noRevAvail` unless permitted by trust-store policy.
- **CA Issuance Lint Checks**: CAs should enforce pre-issuance linting to guarantee that `noRevAvail` is never emitted alongside `cRLDistributionPoints`, `freshestCRL`, or `id-ad-ocsp`, and never emitted in any certificate with `basicConstraints.cA = TRUE`.

## Primary Sources

- [RFC 9608: No Revocation Available for X.509 Public Key Certificates](https://www.rfc-editor.org/info/rfc9608/)
- [IETF LAMPS Working Group Draft: draft-ietf-lamps-norevavail](https://datatracker.ietf.org/doc/html/draft-ietf-lamps-norevavail-00)
  RFC 9608 (_No Revocation Available for X.509 Public Key Certificates_, Standards Track, June 2024, R. Housley) updates RFC 5280 to define the `id-ce-noRevAvail` X.509 v3 certificate extension. Originally specified in ITU-T X.509 for attribute certificates, RFC 9608 formally profiles `noRevAvail` for end-entity public key certificates where the issuing Certification Authority (CA) will never publish revocation status information.
  RFC 9608 updates Section 6.1.3, Step (a)(3) of RFC 5280 (_Basic Certificate Processing_):
