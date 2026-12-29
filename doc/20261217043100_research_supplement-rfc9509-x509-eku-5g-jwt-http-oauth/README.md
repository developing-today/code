# Research Supplement: RFC 9509 -- X.509 Extended Key Usage (EKU) for 5G Network Functions

- **Batch**: `21513-b282` (`Track B`, cells `B373`-`B375`)
- **Primary Source**: IETF RFC 9509, _X.509 Certificate Extended Key Usage (EKU) for 5G Network Functions_, March 2024 (`https://www.rfc-editor.org/info/rfc9509/`)
- **Scope**: Additive, docs-only PKI reference covering the three `KeyPurposeId` OIDs defined by RFC 9509, their required X.509 `keyUsage` (KU) pairings, EKU policy exclusions, and privacy/Certificate Transparency considerations.

## 1. Defined `KeyPurposeId` Object Identifiers

RFC 9509 defines three interoperable `KeyPurposeId` values for inclusion in the X.509 v3 Extended Key Usage (EKU) extension (`RFC 5280`). Although motivated by 3GPP 5G internal PKI for Network Functions (NFs) and Security Edge Protection Proxies (SEPPs), the OIDs may be used in general deployments as well:

| `KeyPurposeId` Name             | OID Arc        | Cryptographic Purpose                                                                          | Required `keyUsage` (KU)                                              |
| :------------------------------ | :------------- | :--------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| `id-kp-jwt`                     | `{ id-kp 37 }` | Using JSON Web Tokens (JWTs) -- JWS signature validation or JWE encryption                     | `digitalSignature` or `nonRepudiation` (JWS); `keyEncipherment` (JWE) |
| `id-kp-httpContentEncrypt`      | `{ id-kp 38 }` | Encrypting JSON objects in HTTP messages (e.g., RSAES-OAEP CEK wrapping for JWE between SEPPs) | `keyEncipherment`                                                     |
| `id-kp-oauthAccessTokenSigning` | `{ id-kp 39 }` | Signing OAuth 2.0 access tokens                                                                | `digitalSignature` or `nonRepudiation`                                |

## 2. EKU Policy Rules and CA Implications

- **Coexistence with other EKUs**: Including `id-kp-jwt`, `id-kp-httpContentEncrypt`, or `id-kp-oauthAccessTokenSigning` does not preclude including other `KeyPurposeId` values in the same end-entity certificate.
- **Disallowing wildcard or missing EKU**: Relying parties enforcing strict purpose separation treat the presence of `anyExtendedKeyUsage` (RFC 5280 Section 4.2.1.12) or the complete absence of the EKU extension as excluded/unacceptable rather than implicitly permitted.
- **Criticality**: Per RFC 5280, the EKU extension may be marked either critical or non-critical at the issuer's option.

## 3. Privacy and Certificate Transparency Considerations

In protocols that transmit certificates in cleartext (such as TLS 1.2) or when certificates are issued by public CAs and logged in Certificate Transparency (RFC 9162) logs, specific EKU OIDs expose the operational role of the certified endpoint to passive observers or CT monitors. Private internal PKIs avoid public CT exposure, while TLS 1.3 encrypts certificate messages on the wire.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes RFC 9509 EKU assignments and validation rules for PKI profile design without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 9509, _X.509 Certificate Extended Key Usage (EKU) for 5G Network Functions_, March 2024 (`https://www.rfc-editor.org/info/rfc9509/`)
  | `KeyPurposeId` Name | OID Arc | Cryptographic Purpose | Required `keyUsage` (KU) |
  | :--- | :--- | :--- | :--- |
  | `id-kp-jwt` | `{ id-kp 37 }` | Using JSON Web Tokens (JWTs) -- JWS signature validation or JWE encryption | `digitalSignature` or `nonRepudiation` (JWS); `keyEncipherment` (JWE) |
  | `id-kp-httpContentEncrypt` | `{ id-kp 38 }` | Encrypting JSON objects in HTTP messages (e.g., RSAES-OAEP CEK wrapping for JWE between SEPPs) | `keyEncipherment` |
  | `id-kp-oauthAccessTokenSigning` | `{ id-kp 39 }` | Signing OAuth 2.0 access tokens | `digitalSignature` or `nonRepudiation` |
