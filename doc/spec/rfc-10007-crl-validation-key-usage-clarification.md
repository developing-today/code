# RFC 10007: Clarification to Processing Key Usage Values During Certificate Revocation List (CRL) Validation

## Metadata

- **RFC:** 10007
- **Title:** Clarification to Processing Key Usage Values During Certificate Revocation List (CRL) Validation
- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Limited Additional Mechanisms for PKIX and SMIME (LAMPS) WG / Security Area (SEC)
- **Published:** June 2026
- **DOI:** 10.17487/RFC10007
- **Authors:** C. Bonnell (DigiCert, Inc.), T. Ito (SECOM CO., LTD.), T. Okubo (Penguin Securities Pte. Ltd.)
- **Relations:** Updates RFC 5280 (Section 6.3.3)
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10007/

## 1. Problem Statement and Vulnerability (Sections 1, 3)

RFC 5280 Section 4.2.1.3 requires CRL issuer certificates to include the `keyUsage` extension with the `cRLSign` bit asserted. However, the CRL validation algorithm in RFC 5280 Section 6.3.3 step (f) originally stated: _"If a key usage extension is present in the CRL issuer's certificate, verify that the cRLSign bit is set."_

Because RFC 5280 Section 4 permits issuing non-CA / non-CRL end-entity certificates without a `keyUsage` extension, this conditional check creates a key-confusion vulnerability with **indirect CRLs**:

1. A CA delegates CRL issuance to subject `X` by certifying key `A` with `keyUsage = cRLSign` and referencing subject `X`'s Distinguished Name (DN) in `crlDistributionPoints.cRLIssuer` of target certificates.
2. The same CA also issues subject `X` an ordinary end-entity certificate for key `B` (for example, an S/MIME or document-signing key stored on a lower-security host) that **omits** the `keyUsage` extension.
3. Subject `X` (or an attacker who compromises key `B`) signs a forged indirect CRL with key `B` and publishes it at the distribution point.
4. Under unmodified RFC 5280 Section 6.3.3(f), relying parties validate the CRL because the issuer DN matches and the `cRLSign` check is silently skipped when `keyUsage` is absent.

## 2. Normative Amendment to RFC 5280 Section 6.3.3 (Section 4)

RFC 10007 replaces step `(f)` of the complete CRL validation algorithm in RFC 5280 Section 6.3.3 as follows:

- **OLD:** Obtain and validate the certification path for the issuer of the complete CRL. The trust anchor for the certification path MUST be the same as the trust anchor used to validate the target certificate. If a key usage extension is present in the CRL issuer's certificate, verify that the `cRLSign` bit is set.
- **NEW:** Obtain and validate the certification path for the issuer of the complete CRL. The trust anchor for the certification path MUST be the same as the trust anchor used to validate the target certificate. **If the version of the CRL issuer's certificate is version 3 (v3), then verify that the key usage extension is present and verify that the `cRLSign` bit is set.**

### Scope Boundary for X.509 v1 and v2 Certificates

The mandatory `keyUsage` presence check applies strictly to **X.509 version 3 (v3)** CRL issuer certificates. Version 1 (`v1`) and version 2 (`v2`) X.509 certificates lack an `extensions` field and are therefore exempt from this check.

## 3. Operational, Security, and IANA Considerations (Sections 5-6)

- **Interoperability Impact:** Relying parties implementing RFC 10007 will reject CRLs signed by v3 CRL issuer certificates that omit the `keyUsage` extension.
- **CA Guidance:** CAs are **RECOMMENDED** to include the `keyUsage` extension (with `cRLSign` asserted) in all v3 certificates intended for CRL verification.
- **Fallback Mitigation:** Where legacy CRL issuer certificate profiles cannot be updated, the PKI policy management authority **SHOULD** enforce unique Subject Distinguished Names (DNs) across certificates issued for distinct purposes so non-CRL keys cannot match `cRLIssuer`.
- **IANA:** RFC 10007 defines no IANA actions.
