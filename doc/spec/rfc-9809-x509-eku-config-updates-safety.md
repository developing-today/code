# RFC 9809: X.509 Certificate Extended Key Usage (EKU) for Configuration, Updates, and Safety-Critical Communication

## 1. Document Metadata

- **Identifier:** RFC 9809
- **Title:** X.509 Certificate Extended Key Usage (EKU) for Configuration, Updates, and Safety-Critical Communication
- **Status:** Proposed Standard (July 2025)
- **Authors:** H. Brockhaus, D. Goltzsche
- **Working Group / Area:** IETF LAMPS, Security (SEC) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9809/
- **Related Standards:** RFC 5280 (X.509 PKI Profile), RFC 9336 (X.509 EKU for Document Signing)

## 2. Purpose and Motivation

Industrial automation, embedded devices, and safety-critical systems frequently rely on X.509 v3 certificates (RFC 5280) to authenticate signed configuration files, trust anchor updates, firmware/software update packages, and safety-critical network peers. Generic Extended Key Usage (EKU) values such as `id-kp-codeSigning` or `id-kp-serverAuth` are too broad to prevent cross-context misuse of signing or authentication keys.

RFC 9809 defines four purpose-specific `KeyPurposeId` Object Identifiers (OIDs) under `id-kp` (`1.3.6.1.5.5.7.3`) so relying parties can enforce strict key-purpose separation.

## 3. Defined Extended Key Usage OIDs

Base arc: `id-kp OBJECT IDENTIFIER ::= { id-pkix 3 }` (`1.3.6.1.5.5.7.3`).

| Symbol                           | OID                  | Scope and Intended Purpose                                                                                             |
| :------------------------------- | :------------------- | :--------------------------------------------------------------------------------------------------------------------- |
| `id-kp-configSigning`            | `1.3.6.1.5.5.7.3.41` | Signing general-purpose configuration files (for example, XML, YAML, or JSON device or system configurations).         |
| `id-kp-trustAnchorConfigSigning` | `1.3.6.1.5.5.7.3.42` | Signing trust anchor configuration files that add, modify, or remove device trust anchors.                             |
| `id-kp-updatePackageSigning`     | `1.3.6.1.5.5.7.3.43` | Signing software, firmware, or bootloader update packages.                                                             |
| `id-kp-safetyCommunication`      | `1.3.6.1.5.5.7.3.44` | Authenticating peers participating in safety-critical communication over TLS or other transport/application protocols. |

## 4. Certificate Profile and Validation Rules

### 4.1 Combination and Mutual Exclusion

- The four EKU OIDs are not intrinsically mutually exclusive at the syntax level.
- Technical standards, domain profiles, and Certification Policies (CPs) define which EKU combinations are permitted or prohibited (following the guidance in RFC 9336 Section 4). In high-assurance environments, separating trust-anchor configuration signing from general configuration signing or update signing limits blast radius if a key is compromised.

### 4.2 Verifier and Requester Obligations

- **Verifiers:** Relying-party verifiers SHOULD require the matching EKU OID in the end-entity certificate before accepting a configuration file, trust anchor update, software/firmware package, or safety-critical peer identity.
- **Requesters and CAs:** Certificate requesters that know a relying party mandates one of these EKUs MUST enforce inclusion of the required EKU in the issued certificate and MUST ensure the `Key Usage` extension is consistent with the cryptographic operation:
  - `digitalSignature` for signature verification (configuration signing, trust anchor config signing, update package signing, and signature-based peer authentication).
  - `keyEncipherment` when the certificate key is used for public-key encryption.
  - `keyAgreement` when the certificate key is used for key agreement.

## 5. Privacy and Security Considerations

- **Certificate visibility in transit and logs:** EKU extensions reveal the operational role of a certificate holder (such as safety-critical communication or trust anchor management). In TLS 1.2 (RFC 5246), certificates are transmitted in the clear during the handshake, and certificates logged to public Certificate Transparency (CT) logs (RFC 9162) are publicly inspectable.
- **TLS 1.3 mitigation:** TLS 1.3 (RFC 8446) encrypts handshake certificates, reducing passive eavesdropping exposure on the wire.
- **Key isolation:** Separating keys by EKU prevents a compromise of a general configuration signing key from being abused to install malicious firmware updates or inject rogue trust anchors.

## 6. IANA Considerations

- Registers decimal values `41`, `42`, `43`, and `44` in the `SMI Security for PKIX Extended Key Purpose` registry for `id-kp-configSigning`, `id-kp-trustAnchorConfigSigning`, `id-kp-updatePackageSigning`, and `id-kp-safetyCommunication`.
- Registers ASN.1 module `Automation-EKU` (`id-mod-config-update-sc-eku`, decimal `117`) in the `SMI Security for PKIX Module Identifier` registry.
