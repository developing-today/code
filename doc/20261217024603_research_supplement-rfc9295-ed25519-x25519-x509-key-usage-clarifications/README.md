# Research Supplement: RFC 9295 -- X.509 `keyUsage` Clarifications for Ed25519, Ed448, X25519, and X448

- **Batch**: `21513-b279` (`Track B`, cells `B370`-`B372`)
- **Primary Source**: IETF RFC 9295, _Clarifications for Ed25519, Ed448, X25519, and X448 Algorithm Identifiers_, September 2022 (`https://www.rfc-editor.org/info/rfc9295/`)
- **Updates**: Replaces Section 5 of RFC 8410 (`https://www.rfc-editor.org/info/rfc8410/`)
- **Scope**: Additive, docs-only PKI reference detailing required, optional, and explicitly forbidden X.509 `keyUsage` bits for Curve25519/Curve448 key agreement and EdDSA signature certificates.

## 1. Motivation for Updating RFC 8410

RFC 8410 defined `SubjectPublicKeyInfo` algorithm identifiers (`id-X25519`, `id-X448`, `id-Ed25519`, `id-Ed448`) and listed permissible `keyUsage` bits, but omitted explicit prohibitions on invalid bits (including `keyEncipherment` and `dataEncipherment`) and left ambiguity addressed by Errata 5696 regarding `keyCertSign` on certification authority (CA) certificates. RFC 9295 resolves both gaps by replacing Section 5 of RFC 8410 with Section 3.

## 2. Normative `keyUsage` Matrix (When Extension Is Present)

| SubjectPublicKeyInfo Algorithm & Certificate Role   | MUST Be Present                                                 | MAY Be Present                                                  | MUST NOT Be Present                                                                                   |
| :-------------------------------------------------- | :-------------------------------------------------------------- | :-------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| `id-X25519` or `id-X448` (any certificate)          | `keyAgreement`                                                  | At most one of `encipherOnly`, `decipherOnly`                   | `digitalSignature`, `nonRepudiation`, `keyEncipherment`, `dataEncipherment`, `keyCertSign`, `cRLSign` |
| `id-Ed25519` or `id-Ed448` (end-entity certificate) | At least one of `nonRepudiation`, `digitalSignature`, `cRLSign` | Other bits from the required set                                | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `keyCertSign`, `encipherOnly`, `decipherOnly`  |
| `id-Ed25519` or `id-Ed448` (CRL issuer certificate) | `cRLSign` (plus `keyCertSign` if also a CA)                     | Zero or more of `nonRepudiation`, `digitalSignature`            | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, `decipherOnly`                 |
| `id-Ed25519` or `id-Ed448` (CA certificate)         | `keyCertSign`                                                   | Zero or more of `nonRepudiation`, `digitalSignature`, `cRLSign` | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, `decipherOnly`                 |

## 3. Validator and Profile Enforcement Notes

- **Key-agreement vs. encryption separation**: Because X25519 and X448 perform Elliptic Curve Diffie-Hellman key agreement rather than direct key transport or bulk encryption, validators must reject `keyEncipherment` and `dataEncipherment` whenever `keyUsage` is present.
- **Single-direction modifier rule**: For `id-X25519` / `id-X448`, RFC 9295 permits at most one of `encipherOnly` or `decipherOnly` alongside `keyAgreement`, never both simultaneously.
- **CA and CRL issuer separation**: Ed25519/Ed448 end-entity certificates must never assert `keyCertSign`, whereas CA certificates asserting `keyUsage` must always include `keyCertSign` (resolving RFC 8410 Errata 5696).

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It captures RFC 9295 normative X.509 validation rules for PKI and certificate-linter reference without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 9295, _Clarifications for Ed25519, Ed448, X25519, and X448 Algorithm Identifiers_, September 2022 (`https://www.rfc-editor.org/info/rfc9295/`)
  | SubjectPublicKeyInfo Algorithm & Certificate Role | MUST Be Present | MAY Be Present | MUST NOT Be Present |
  | :--- | :--- | :--- | :--- |
  | `id-X25519` or `id-X448` (any certificate) | `keyAgreement` | At most one of `encipherOnly`, `decipherOnly` | `digitalSignature`, `nonRepudiation`, `keyEncipherment`, `dataEncipherment`, `keyCertSign`, `cRLSign` |
  | `id-Ed25519` or `id-Ed448` (end-entity certificate) | At least one of `nonRepudiation`, `digitalSignature`, `cRLSign` | Other bits from the required set | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `keyCertSign`, `encipherOnly`, `decipherOnly` |
  | `id-Ed25519` or `id-Ed448` (CRL issuer certificate) | `cRLSign` (plus `keyCertSign` if also a CA) | Zero or more of `nonRepudiation`, `digitalSignature` | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, `decipherOnly` |
  | `id-Ed25519` or `id-Ed448` (CA certificate) | `keyCertSign` | Zero or more of `nonRepudiation`, `digitalSignature`, `cRLSign` | `keyEncipherment`, `dataEncipherment`, `keyAgreement`, `encipherOnly`, `decipherOnly` |
