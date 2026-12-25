# RFC 5280: Internet X.509 Public Key Infrastructure Certificate and CRL Profile

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track B (`B403`-`B405`)
- **Primary Source**:
  - D. Cooper et al., _Internet X.509 Public Key Infrastructure Certificate and Certificate Revocation List (CRL) Profile_, IETF Standards Track, RFC 5280 (May 2008; obsoletes RFC 3280): https://www.rfc-editor.org/info/rfc5280/

## 1. Profile Scope & Certificate Structure

RFC 5280 profiles **X.509 v3** public key certificates and **X.509 v2** Certificate Revocation Lists (CRLs) for Internet PKI interoperability (PKIX). It defines:

- **Trust anchors & end-entity certificates**: Self-signed root certificates convey trust-anchor public keys to start certification paths; end-entity certificates are issued to subjects not authorized to issue subordinate certificates.
- **Standard & Internet extensions (Section 4.2)**: Each extension carries an OID, an optional boolean `critical` flag, and a DER-encoded value. A relying party **MUST reject** any certificate containing an unrecognized extension marked `critical`, and MAY ignore unrecognized non-critical extensions.

## 2. Key Extensions & Constraints

- **`Basic Constraints` (Section 4.2.1.9)**: Identifies whether the subject is a CA (`cA = TRUE`) and optionally caps subordinate intermediate depth via `pathLenConstraint`. MUST appear as critical in all CA certificates.
- **`Key Usage` (Section 4.2.1.3)**: Bitmask restricting cryptographic purposes (`digitalSignature`, `keyEncipherment`, `keyCertSign`, `cRLSign`, etc.). CA certificates signing certificates assert `keyCertSign`; CRL issuers assert `cRLSign`.
- **`Extended Key Usage` (EKU, Section 4.2.1.12)**: Lists specific `KeyPurposeId` OIDs (e.g., serverAuth, clientAuth, codeSigning) further refining permitted uses.
- **`Subject Alternative Name` (SAN, Section 4.2.1.6)**: Carries typed identities (`dNSName`, `iPAddress`, `rfc822Name`, `uniformResourceIdentifier`, `otherName`).
- **`Name Constraints` & `Policy Constraints` (Sections 4.2.1.10--4.2.1.11)**: Restrict permitted/excluded subtrees for subordinate CA issuance and enforce explicit certificate policy checks (RFC 5280 requires `policyConstraints` to be marked critical).
- **`Authority Information Access` (AIA) & `CRL Distribution Points`**: Point relying parties to issuer certificates, OCSP responders, and CRL endpoints.

## 3. Certification Path Validation (Section 6)

RFC 5280 Section 6 specifies the normative state-machine algorithm for validating a candidate chain of length `n` from a trust anchor to a target end-entity certificate:

1. **Cryptographic & syntactic checks**: Verify each certificate's signature using the working public key and algorithm parameters from the preceding certificate, check validity interval (`notBefore <= t <= notAfter`), and confirm issuer/subject DN chaining.
2. **Revocation checks**: Confirm the certificate is not revoked via CRL (verifying CRL signature, issuer `cRLSign` key usage, and freshness) or OCSP (unless bypassed by short-lived `noRevAvail` updates such as RFC 9608).
3. **Constraint enforcement**: Validate `Name Constraints` against every subject/SAN in the chain, enforce `Basic Constraints` (`cA = TRUE` and `pathLenConstraint` countdown on every intermediate), and intersect certificate policies (note: subsequent RFC updates replace the worst-case exponential policy-tree construction with an equivalent DoS-resistant algorithm).
4. **Critical extension audit**: Reject if any unconsumed `critical` extension remains on any certificate in the path.

## 4. Verification Checklist for PKI & TLS Validators

- Verify path validators reject unknown `critical` extensions and enforce `Basic Constraints` (`cA = TRUE`, `pathLenConstraint`) on every intermediate CA.
- Confirm CRL validation checks `cRLSign` in the CRL issuer's `Key Usage` extension.
- Guard policy-tree validation against exponential-blowup inputs from malicious certificate chains.
  - D. Cooper et al., *Internet X.509 Public Key Infrastructure Certificate and Certificate Revocation List (CRL) Profile*, IETF Standards Track, RFC 5280 (May 2008; obsoletes RFC 3280): https://www.rfc-editor.org/info/rfc5280/
