# RFC 9733 -- BRSKI with Alternative Enrollment (BRSKI-AE)

- **RFC**: 9733
- **Title**: BRSKI with Alternative Enrollment (BRSKI-AE)
- **Authors**: D. von Oheimb (Ed., Siemens), S. Fries (Siemens), H. Brockhaus (Siemens)
- **Published**: March 2025
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: IETF ANIMA Working Group / Operations and Management Area (OPS)
- **DOI**: https://doi.org/10.17487/RFC9733
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9733/
- **Related Specifications**: RFC 8995 (BRSKI), RFC 9483 (Lightweight CMP Profile / LCMPP), RFC 9480 (CMP Updates), RFC 9482 (CoAP Transfer for CMP), RFC 7030 (EST), RFC 8366 (Voucher Artifact), RFC 4210/4211 (CMP/CRMF), RFC 2986 (PKCS #10), RFC 5280 (X.509 PKIX), IEEE 802.1AR-2018 (IDevID/LDevID)

## 1. Purpose and Scope

RFC 9733 specifies Bootstrapping Remote Secure Key Infrastructure with Alternative Enrollment (BRSKI-AE), extending BRSKI (RFC 8995) so pledges can enroll Locally Significant Device Identifier (LDevID) certificates using alternative enrollment protocols -- normatively the Certificate Management Protocol (CMP) profiled by the Lightweight CMP Profile (LCMPP, RFC 9483) -- instead of Enrollment over Secure Transport (EST, RFC 7030). By using **authenticated self-contained objects** signed with the pledge's manufacturer-installed IDevID key, BRSKI-AE enables end-to-end proof of origin across multiple transport hops, off-site/intermittent backend Registration Authorities (RAs), asynchronous enrollment, and key types such as KEM keys that cannot use single-shot PKCS #10 proof of possession.

## 2. Core Cryptographic Requirements (Section 3)

Every BRSKI-AE certification request MUST provide two independent cryptographic properties:

1. **Proof of Possession (PoP)**: Proves possession of the new private key matching the requested public key (e.g., self-signature in CRMF RFC 4211 or PKCS #10 RFC 2986, or indirect/challenge PoP in CRMF for non-signing keys like KEMs).
2. **Proof of Identity (Proof of Origin)**: Transport-independent data origin authentication binding the CSR to the pledge's `IDevID` secret (including a strong pledge identifier such as its serial number). Unlike EST's hop-local TLS `tls-unique` binding (RFC 5929), CMP `PKIProtection` (RFC 9480/9483), CMC (RFC 5272), and SCEP (RFC 8894) preserve verifiable proof of origin end-to-end across intermediaries.

## 3. Architecture and Message Flow (Section 4)

- **Preserved BRSKI Phases**: Discover (Step 1), Identify (Step 2), Voucher Exchange with MASA (Steps 3--4), Voucher Status Telemetry (RFC 8995 Section 5.7), and final Enrollment Status Telemetry (RFC 8995 Section 5.9.4) remain intact.
- **Generalized Enrollment Phase (Section 4.2.4)**:
  - Runs over the existing (D)TLS channel between pledge and domain registrar.
  - Registrar MAY act as a Local RA (LRA), forwarding the pledge's original signed certification request to an on-site or off-site backend RA/CA using the **same** enrollment protocol (preserving end-to-end authentication).
  - Eight abstract messages: (1--2) OPTIONAL CA Certs Request/Response, (3--4) OPTIONAL Attribute Request/Response (e.g., `acp-node-name`, RFC 8994), (5--6) **REQUIRED** Certification Request/Response, and (7--8) OPTIONAL Certificate Confirm / PKI Confirm.
- **Generalized Well-Known Endpoint Addressing (Section 4.3)**:
  - Extends `/.well-known/est/<request>` to `/.well-known/<enrollment-protocol>/<request>` (e.g., `/.well-known/cmp/getcacerts`, `/.well-known/cmp/getcertreqtemplate`, `/.well-known/cmp/initialization`, `/.well-known/cmp/pkcs10`), alongside base BRSKI endpoints (`voucherrequest`, `voucher_status`, `enrollstatus`).

## 4. Normative BRSKI-CMP Instantiation (Section 5.1)

Adherence to the Lightweight CMP Profile (LCMPP, RFC 9483) is **REQUIRED** for BRSKI-CMP:

- **Trust Anchor**: Pledge MUST validate CMP server responses against the `pinned-domain-cert` established by the BRSKI voucher. Additional trust anchors SHOULD be returned in the `caPubs` field of the certification response.
- **Operations**: CA Certs (RFC 9483 Section 4.3.1, optional), Attributes (Section 4.3.3, optional), Certification Request/Response via CRMF (Section 4.1.1) or PKCS #10 (Section 4.1.4) with IDevID signature protection (Section 3.2), optional Certificate Confirm (Section 4.1.1), and delayed/asynchronous delivery (Sections 4.4 and 5.1.2).
- **Registrar Consent Forwarding**: When forwarding to a backend RA/CA, the registrar is RECOMMENDED to wrap the pledge's certification request in a nested CMP message signed with its own credentials (RFC 9483 Section 5.2.2.1), proving registrar consent while preserving the pledge's original signature.
- **Constrained / CoAP Support**: Compatible with cBRSKI over CoAP/DTLS using CoAP Transfer for CMP (RFC 9482).
- **Minimalist Discovery**: In the absence of generalized BRSKI capability discovery, pledges MAY use RFC 8995 Appendix B discovery with service name `brski-reg-cmp` (does not support join proxies).

## 5. IANA, Security, and Privacy Considerations

- **IANA Registration (Section 6)**: Registered TCP service name `brski-reg-cmp` in the Service Name and Transport Protocol Port Number Registry ("Bootstrapping Remote Secure Key Infrastructure registrar with CMP capabilities according to the Lightweight CMP Profile (LCMPP)").
- **Security (Section 7)**: Even when RA logic is delegated off-site, the CA/RA MUST NOT issue an LDevID without registrar consent (enforced via implicit consent, out-of-band authorization database, in-channel consent message, or registrar nested co-signature).
- **Privacy (Section 8)**: CMP messages themselves are unencrypted and could reveal bootstrapping device identities to eavesdroppers; transport encryption (TLS between pledge and registrar, plus encrypted onward transport to backend PKI) SHOULD be used.
