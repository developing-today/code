# RFC 9809 Living Specification: X.509 Certificate EKU for Configuration, Updates, and Safety-Critical Communication

- **Batch / Track**: `21513-b700` / Track G (`G925-G927`)
- **Primary Source**: [RFC 9809](https://www.rfc-editor.org/info/rfc9809/) -- _X.509 Certificate Extended Key Usage (EKU) for Configuration, Updates, and Safety-Critical Communication_ (IETF Standards Track, Proposed Standard, July 2025; H. Brockhaus, D. Goltzsche; LAMPS WG, SEC Area; DOI `10.17487/RFC9809`)
- **Builds On**: RFC 5280 (X.509 PKI Certificate and CRL Profile), RFC 9336 (Document Signing EKU and permitted/excluded EKU policy procedure)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Segregation-of-Duties Rationale

RFC 9809 defines four standardized `KeyPurposeId` OIDs for the X.509 v3 Extended Key Usage (EKU) extension (`ExtKeyUsageSyntax ::= SEQUENCE SIZE (1..MAX) OF KeyPurposeId`). Using explicit, standardized EKUs prevents cross-application key misuse -- for example, preventing a general code-signing (`id-kp-codeSigning`), document-signing (`id-kp-documentSigning`), or unconstrained (`anyExtendedKeyUsage`) certificate from validating trust-anchor store updates or safety-critical transport peers.

Although initially motivated by industrial automation and rail automation (e.g., EU Cyber Resilience Act, IEC 62443, and Europe's Rail System Pillar), the OID definitions are intentionally broad for multi-vendor interoperability across regulated and high-assurance systems.

## 2. Defined `KeyPurposeId` OIDs and Key Usage Pairing

All four OIDs sit under `id-kp ::= { iso(1) identified-organization(3) dod(6) internet(1) security(5) mechanisms(5) pkix(7) 3 }` (`1.3.6.1.5.5.7.3`):

| Decimal | Symbol                           | OID                  | Intended Usage                                                                                |
| ------- | -------------------------------- | -------------------- | --------------------------------------------------------------------------------------------- |
| `41`    | `id-kp-configSigning`            | `1.3.6.1.5.5.7.3.41` | Verifying signatures of general-purpose configuration files (XML, YAML, JSON, etc.)           |
| `42`    | `id-kp-trustAnchorConfigSigning` | `1.3.6.1.5.5.7.3.42` | Verifying signatures of trust anchor configuration files that add/remove device trust anchors |
| `43`    | `id-kp-updatePackageSigning`     | `1.3.6.1.5.5.7.3.43` | Verifying signatures of software/firmware update packages (bootloader, firmware, safety apps) |
| `44`    | `id-kp-safetyCommunication`      | `1.3.6.1.5.5.7.3.44` | Authenticating communication peers for safety-critical communication (TLS or other protocols) |

### 2.1 Normative Enforcement Rules

1. **Relying Party Verification**: Verifiers SHOULD require the matching `KeyPurposeId` in the EKU extension for each of the four domains.
2. **Requester Enforcement**: When certificate users are mandated to check these EKUs, the requester MUST enforce inclusion of the EKU and MUST ensure the Key Usage (KU) extension sets `digitalSignature` for signature verification, `keyEncipherment` for public key encryption, and `keyAgreement` for key agreement.
3. **Combination Policies**: None of the four OIDs are intrinsically mutually exclusive in RFC 9809; however, application standards and PKI certificate policies SHOULD specify `permitted` and `excluded` `KeyPurposeId` combinations per Section 4 of RFC 9336 (for instance, forbidding `anyExtendedKeyUsage`, forbidding combining `id-kp-safetyCommunication` with `id-kp-trustAnchorConfigSigning`, or permitting `id-kp-safetyCommunication` alongside `id-kp-clientAuth`/`id-kp-serverAuth`).

## 3. ASN.1 Module and IANA Registrations

- **IANA SMI Security for PKIX Module Identifier**: Decimal `117` -> `id-mod-config-update-sc-eku` (`Automation-EKU`, `1.3.6.1.5.5.7.0.117`).
- **IANA SMI Security for PKIX Extended Key Purpose**: Decimals `41`, `42`, `43`, `44` as listed above.

```asn1
Automation-EKU
  { iso(1) identified-organization(3) dod(6) internet(1) security(5)
    mechanisms(5) pkix(7) id-mod(0) id-mod-config-update-sc-eku(117) }
DEFINITIONS IMPLICIT TAGS ::=
BEGIN
  id-kp OBJECT IDENTIFIER ::= { iso(1) identified-organization(3) dod(6)
    internet(1) security(5) mechanisms(5) pkix(7) kp(3) }
  id-kp-configSigning            OBJECT IDENTIFIER ::= { id-kp 41 }
  id-kp-trustAnchorConfigSigning OBJECT IDENTIFIER ::= { id-kp 42 }
  id-kp-updatePackageSigning     OBJECT IDENTIFIER ::= { id-kp 43 }
  id-kp-safetyCommunication      OBJECT IDENTIFIER ::= { id-kp 44 }
END
```

## 4. Security, Privacy, and Platform Mapping

- **Security**: Reduces cross-protocol and privilege-escalation risk by separating routine config signing, trust-anchor mutation, firmware/software update signing, and live safety-critical peer authentication.
- **Privacy**: In cleartext certificate handshakes (such as TLS 1.2) or public Certificate Transparency logs (RFC 9162), explicit EKUs reveal the certificate's operational role to observers; TLS 1.3 (RFC 8446) encrypts certificates in transit.
- **Mapping to `developing-today/code`**: Directly aligns with capability-scoped signing policies in `id-caps`, `fleet` agent deployment bundles, and trust-store rotation: enforcing distinct EKU/KU profiles for signed configuration manifests (`41`), trust-anchor updates (`42`), and release/binary update packages (`43`) while rejecting `anyExtendedKeyUsage`.
