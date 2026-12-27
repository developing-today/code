# RFC 9608: No Revocation Available for X.509 Public Key Certificates

## Document Metadata

| Field                | Value                                                                |
| -------------------- | -------------------------------------------------------------------- |
| RFC Number           | RFC 9608                                                             |
| Title                | No Revocation Available for X.509 Public Key Certificates            |
| Category             | Standards Track (Proposed Standard)                                  |
| Published            | June 2024                                                            |
| Updates              | RFC 5280                                                             |
| Authors              | R. Housley (Vigil Security), T. Okubo (DigiCert), J. Mandel (AKAYLA) |
| Working Group / Area | LAMPS / Security (SEC)                                               |
| Stream               | IETF                                                                 |
| DOI                  | 10.17487/RFC9608                                                     |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9608/                             |

## 1. Overview and Scope

RFC 9608 defines the `noRevAvail` X.509v3 certificate extension for public key certificates, adopting the ITU-T X.509-2019/Cor.2-2023 update that extended `noRevAvail` from attribute certificates (previously profiled in RFC 3281) to public key certificates. When included by a Certification Authority (CA), `noRevAvail` declares that no revocation information will ever be published for that end-entity certificate.

The extension targets two primary operational profiles where revocation checking is either unnecessary or infeasible:

- **Short-lived certificates**: Certificates with validity windows short enough that revocation infrastructure provides no practical security benefit (such as automated ACME short-lived certificates).
- **Never-expiring factory device identities**: Hardware-bound IEEE 802.1AR Initial Device Identifier (IDevID) certificates issued during manufacturing with `notAfter` set to `99991231235959Z`, where long-term CRL or OCSP maintenance is not provided.

## 2. Extension Syntax and Encoding

The `noRevAvail` extension is identified by OID `id-ce-noRevAvail` under the standard X.509 `id-ce` arc (`2.5.29`):

| Parameter               | Normative Value                                       |
| ----------------------- | ----------------------------------------------------- |
| Extension Name          | `noRevAvail`                                          |
| ASN.1 Identifier        | `id-ce-noRevAvail OBJECT IDENTIFIER ::= { id-ce 56 }` |
| Dotted OID              | `2.5.29.56`                                           |
| ASN.1 Syntax            | `NoRevAvail ::= NULL`                                 |
| DER `extnValue` Payload | `0500`H (2-byte DER encoding of ASN.1 `NULL`)         |
| Criticality             | MUST be non-critical (`FALSE`)                        |

Because criticality MUST be `FALSE`, legacy relying parties that do not recognize `id-ce-noRevAvail` ignore the extension without failing basic certificate parsing, while RFC 9608-aware validators skip revocation lookups for the certificate.

## 3. Issuance Constraints and Mutual Exclusions

RFC 9608 imposes strict structural rules on CAs issuing certificates with `noRevAvail` and on relying parties validating them:

1. **End-entity only**: The `noRevAvail` extension MUST NOT be present in CA certificates (certificates with `basicConstraints` asserting `cA=TRUE`).
2. **No CRL Distribution Points**: A certificate containing `noRevAvail` MUST NOT also include the `CRL Distribution Points` extension (RFC 5280 Section 4.2.1.13).
3. **No Freshest CRL**: A certificate containing `noRevAvail` MUST NOT also include the `Freshest CRL` (Delta CRL Distribution Point) extension (RFC 5280 Section 4.2.1.15).
4. **No OCSP in Authority Information Access**: A certificate containing `noRevAvail` MUST NOT also include an `Authority Information Access` extension (RFC 5280 Section 4.2.2.1) containing an `id-ad-ocsp` access method. (Non-OCSP AIA access methods, such as `id-ad-caIssuers`, are not prohibited.)
5. **Mandatory invalidity on conflict**: If a certificate violates any of these rules (appears in a CA certificate or coexists with CRLDP, Freshest CRL, or AIA `id-ad-ocsp`), relying parties MUST treat the certificate as invalid.

## 4. Update to RFC 5280 Certification Path Validation

RFC 9608 updates RFC 5280 Section 6.1.3 ("Basic Certificate Processing"), Step (a)(3), which normally requires the validator to verify that the certificate has not been revoked at the validation time.

Under RFC 9608, when processing an end-entity certificate during path validation:

- If the certificate contains `noRevAvail` (`2.5.29.56`) or the OCSP `id-pkix-ocsp-nocheck` extension (RFC 6960), the validator skips revocation status checking for that certificate.
- Revocation checking for all ancestor CA certificates in the certification path remains governed by RFC 5280 and local policy.

### Distinction from `id-pkix-ocsp-nocheck`

RFC 9608 explicitly clarifies that `noRevAvail` is NOT a substitute for `id-pkix-ocsp-nocheck` (RFC 6960) in OCSP responder certificates. OCSP clients expect `ocsp-nocheck` to authorize skipping revocation checks on an OCSP signing certificate; `noRevAvail` may coexist with `ocsp-nocheck` if a CA wishes to signal both, but must not replace it.

## 5. Security Considerations

- **No individual remediation**: Once a CA issues a certificate containing `noRevAvail`, the CA cannot revoke that single certificate if its private key is compromised or if it was misissued. For a long-lived certificate, the only PKI-level remediation is revoking the issuing CA certificate itself, which invalidates every sibling certificate issued by that CA.
- **Short lifetime discipline**: CAs should restrict `noRevAvail` to certificates whose exposure window is bounded by a short `notAfter` lifetime or to constrained environments (such as factory IDevID onboarding) where higher-layer enrollment or allow-listing governs trust.
- **Consistent policy enforcement**: Validators MUST enforce the mutual-exclusion invalidity check (Section 3) so misconfigured or maliciously crafted certificates cannot exploit ambiguous revocation semantics across heterogeneous TLS or PKI stacks.

## 6. IANA Considerations

RFC 9608 registers one ASN.1 module identifier in the IANA `SMI Security for PKIX Module Identifier` registry (`1.3.6.1.5.5.7.0`):

| Decimal | Description         | Reference |
| ------- | ------------------- | --------- |
| `110`   | `id-mod-noRevAvail` | RFC 9608  |

## 7. Implementation Checklist

- Parse `2.5.29.56` (`id-ce-noRevAvail`) and verify `critical == false` and DER value equals `05 00` (`NULL`).
- Reject as invalid any certificate carrying `noRevAvail` that also sets `basicConstraints.cA = TRUE`.
- Reject as invalid any certificate carrying `noRevAvail` alongside `cRLDistributionPoints` (`2.5.29.31`), `freshestCRL` (`2.5.29.46`), or `authorityInfoAccess` (`1.3.6.1.5.5.7.1.1`) with an `id-ad-ocsp` (`1.3.6.1.5.5.7.48.1`) entry.
- Bypass CRL/OCSP revocation fetches in RFC 5280 Section 6.1.3 Step (a)(3) for valid end-entity certificates carrying `noRevAvail`, while continuing full revocation checks on intermediate CA certificates.
