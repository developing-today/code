# Research Supplement: Track A (A904-A906) -- RFC 9733 BRSKI with Alternative Enrollment (BRSKI-AE)

- **Batch**: `21513-b683` (`primary-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9733: BRSKI with Alternative Enrollment (BRSKI-AE)](https://www.rfc-editor.org/info/rfc9733/) (Proposed Standard, March 2025; D. von Oheimb, Ed., S. Fries, H. Brockhaus; ANIMA WG)
- **Related Standards**: RFC 8995 (BRSKI), RFC 9483 (Lightweight CMP Profile / LCMPP), RFC 9480 (CMP Updates), RFC 9482 (CoAP Transfer for CMP), RFC 7030 (EST), RFC 4211 (CRMF), IEEE 802.1AR-2018

## 1. Executive Summary

RFC 9733 generalizes the enrollment phase of Bootstrapping Remote Secure Key Infrastructure (BRSKI, RFC 8995) by replacing Enrollment over Secure Transport (EST, RFC 7030) with alternative certificate enrollment protocols that wrap certification requests in authenticated self-contained objects. By cryptographically binding proof of origin (signed with the pledge's factory IDevID private key) directly to the certification request rather than relying on hop-by-hop TLS `tls-unique` channel bindings, BRSKI-AE supports multi-hop end-to-end authentication to off-site Registration Authorities (RAs), asynchronous store-and-forward enrollment over intermittent links, and non-signing key types such as Key Encapsulation Mechanism (KEM) keys.

## 2. Normative Architecture & Protocol Mechanics (A904)

### 2.1 Authenticated Self-Contained Objects

RFC 9733 Section 3 requires every certification request to establish two independent cryptographic properties:

1. **Proof of Possession (PoP)**: Demonstrates control of the private key matching the requested LDevID public key via PKCS #10 (RFC 2986) self-signature or CRMF (RFC 4211), where CRMF also accommodates indirect PoP challenges for non-signing key pairs (such as KEM keys).
2. **Proof of Identity (Proof of Origin)**: Binds the CSR to the pledge's manufacturer-installed IDevID credential via an attached digital signature (for example, `PKIProtection` in CMP `PKIMessage`, or CMS wrapping in CMC/SCEP), surviving transport termination at intermediate registrars or proxies.

### 2.2 Generalized Well-Known Endpoint Addressing

Section 4.3 generalizes the BRSKI/EST URI pattern from `/.well-known/est/<request>` to:

- `/.well-known/<enrollment-protocol>/<request>`
- Standard BRSKI voucher/status endpoints remain unchanged (`/.well-known/brski/voucherrequest`, `/.well-known/brski/voucher_status`, `/.well-known/brski/enrollstatus`).
- For CMP instantiated per LCMPP (RFC 9483), normative endpoints include `/.well-known/cmp/getcacerts`, `/.well-known/cmp/getcertreqtemplate`, `/.well-known/cmp/initialization`, and `/.well-known/cmp/pkcs10`.

### 2.3 BRSKI-CMP (LCMPP) Instantiation & Registrar Consent

Section 5.1 mandates adherence to the Lightweight CMP Profile (RFC 9483):

- Server responses MUST validate against the `pinned-domain-cert` trust anchor established during the BRSKI voucher exchange.
- Only Certification Request (5) and Certification Response (6) are mandatory; CA Certs Request (1-2), Attribute Request (3-4), and Certificate Confirm (7-8) are optional and independent of mandatory BRSKI enrollment status telemetry (RFC 8995 Section 5.9.4).
- When a registrar delegates RA validation to a backend PKI, Section 5.1 recommends wrapping the pledge's original signed request inside a nested CMP message signed with the registrar's own credentials (RFC 9483 Section 5.2.2.1) so the backend RA can verify both pledge origin and explicit registrar consent.
- Section 6 registers the TCP service name `brski-reg-cmp` with IANA for minimalist registrar discovery without join proxies.

## 3. Security, Privacy & Offline Deployment Patterns (A905)

- **Preventing Registrar Bypass (Section 7)**: Even when RA logic is offloaded to a central or cloud backend, the CA MUST NOT issue an LDevID without registrar consent (enforced via nested registrar signature, out-of-band allowlist, or authenticated tunnel).
- **Metadata Exposure (Section 8)**: Because CMP messages themselves are signed but unencrypted, eavesdroppers on backend links can observe which devices are onboarding and selectively block them; operators should encrypt registrar-to-RA/CA transport in addition to the required pledge-to-registrar (D)TLS channel.
- **Intermittent & Air-Gapped Scenarios (Appendix A)**: Rolling stock (UNISIG Subset-137), detached building automation via technician-carried transfers, NERC-CIP-005-5 substation perimeters terminating TLS at a DMZ, in-band OCPP EV charger management, and policy-isolated sites all benefit from asynchronous, transport-independent signed enrollment objects.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (A906)

1. **Offline & Multi-Hop Device Onboarding**: When `pkgs/id` nodes onboard via intermittent relays or local registrars, adopting self-contained signed enrollment envelopes (analogous to BRSKI-AE's nested registrar + pledge signature model) decouples identity authorization from live TLS session continuity.
2. **Post-Quantum KEM Key Readiness**: Single-shot self-signed CSRs cannot prove possession for KEM-only keys; planning CRMF-like challenge/response or indirect PoP flows avoids future schema breaks when introducing PQ key-exchange identities.
3. **Explicit Delegation Audit Trail**: Wrapping a client's signed request in an outer registrar attestation preserves end-to-end non-repudiation across untrusted relays while proving local admission policy consent.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, all cited sections match RFC 9733, and the file introduces no broken links or non-ASCII characters.
