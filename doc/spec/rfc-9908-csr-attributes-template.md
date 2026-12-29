# RFC 9908: Clarification and Enhancement of the CSR Attributes Definition in RFC 7030

- **Status:** Proposed Standard (January 2026)
- **Category:** Standards Track (IETF LAMPS Working Group, Security Area)
- **Authors:** M. Richardson (Ed.), O. Friel, D. von Oheimb, D. Harkins
- **DOI:** `10.17487/RFC9908`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9908/
- **Updates:** RFC 7030 (EST), RFC 9148 (EST-coaps)
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 9908 clarifies and enhances the Enrollment over Secure Transport (EST) `/csrattrs` mechanism originally defined in RFC 7030 (Sections 2.6 and 4.5.2) and extended to CoAP in RFC 9148. In practice, RFC 7030's original `CsrAttrs` ASN.1 structure left ambiguity around how an EST server communicates concrete required attribute values (for example, an Autonomic Control Plane `subjectAltName` `otherName` per RFC 8994, specific public key type/curve/size constraints, or hash algorithms) alongside bare OIDs.

RFC 9908 preserves wire-level compatibility with `CsrAttrs ::= SEQUENCE SIZE (0..MAX) OF AttrOrOID` while providing:

1. **Clarifications to the legacy unstructured `CsrAttrs` encoding (Section 3.2)** so existing implementations encode X.509 extensions, key parameters, and bare attribute OIDs unambiguously.
2. **A new structured CSR Template approach (Section 3.4 and Appendix A)** using `CertificationRequestInfoTemplate` and `ExtensionReqTemplate`, enabling servers to express partial or complete `CertificationRequestInfo` templates cleanly.

## 2. Legacy Unstructured `CsrAttrs` Clarifications (Section 3.2)

When using the original `CsrAttrs` representation without the new template attribute:

- **X.509 Extensions (`id-ExtensionReq`):** All requested X.509 extensions MUST be carried inside a single `Attribute` whose `type` is `id-ExtensionReq` (`1.2.840.113549.1.9.14`, identical to PKCS#9 `pkcs-9-at-extensionRequest`). Its `values` SET MUST contain exactly one `Extensions` sequence (RFC 5280), with no duplicate `extnID` entries.
- **Public Key Type, Curve, and Key Size:** Key constraints are expressed using one `Attribute` whose `type` is the key-type OID (such as `ecPublicKey` or `rsaEncryption`) and whose `values` SET is either empty (type only) or a singleton set specifying an elliptic curve OID (e.g., `secp384r1`) or an RSA key modulus length integer (e.g., `4096`).
- **Correction of RFC 7030 Section 4.5.2 `macAddress` Example:** RFC 7030 erroneously placed `macAddress` (`1.3.6.1.1.1.1.22`) inside `id-ExtensionReq`. RFC 9908 clarifies that `macAddress` is a directory attribute, not an X.509 extension, and MUST be requested as a bare OID (or via the structured template) rather than inside `id-ExtensionReq`.

## 3. Structured CSR Template Approach (Section 3.4 & Appendix A)

RFC 9908 defines ASN.1 module `CRITemplateModule` (`id-mod-critemplate`, OID `1.2.840.113549.1.9.16.0.82`) and registers two S/MIME Attributes OIDs under `id-aa` (`1.2.840.113549.1.9.16.2`):

| Symbol                                   | OID                          | Role                                                         |
| ---------------------------------------- | ---------------------------- | ------------------------------------------------------------ |
| `id-mod-critemplate`                     | `1.2.840.113549.1.9.16.0.82` | ASN.1 module identifier for `CRITemplateModule`              |
| `id-aa-certificationRequestInfoTemplate` | `1.2.840.113549.1.9.16.2.61` | Carries `CertificationRequestInfoTemplate` inside `CsrAttrs` |
| `id-aa-extensionReqTemplate`             | `1.2.840.113549.1.9.16.2.62` | Carries `ExtensionReqTemplate` inside `attributes`           |

### 3.1 `CertificationRequestInfoTemplate`

Mirrors PKCS#10 `CertificationRequestInfo` (RFC 2986) with optional fields so the server specifies only what it requires:

- `version`: `INTEGER { v1(0) } (v1, ...)`
- `subject`: `NameTemplate OPTIONAL` -- an RDN sequence where each `SingleAttributeTemplate` has an `OPTIONAL` value, letting the server mandate either an attribute type alone (client fills value) or a fixed type-and-value pair.
- `subjectPKInfo`: `[0] SubjectPublicKeyInfoTemplate OPTIONAL` -- carries `algorithm AlgorithmIdentifier` and `subjectPublicKey BIT STRING OPTIONAL`. When specifying an RSA key size without prescribing a key, a placeholder `subjectPublicKey` of the desired modulus length is used.
- `attributes`: `[1] Attributes` -- carries additional CSR attributes, including at most one extension request attribute.

### 3.2 `ExtensionReqTemplate`

- Contains a sequence of `ExtensionTemplate` entries where `extnValue OCTET STRING OPTIONAL` allows the server to mandate an extension OID whose value the client supplies, or to supply a partially filled extension (such as a `subjectAltName` with an empty `iPAddress` or a NULL-DN `directoryName`).
- **Mutual Exclusion Rule:** `attributes` MUST NOT contain more than one `id-aa-extensionReqTemplate` attribute, and MUST NOT mix `id-ExtensionReq` and `id-aa-extensionReqTemplate` in the same template.

## 4. Coexistence, Interoperability, and Privacy (Sections 4 & 6.1)

- **Server Coexistence:** An EST server MAY include both legacy `CsrAttrs` elements and an `id-aa-certificationRequestInfoTemplate` attribute in the same `/csrattrs` response to support mixed fleets.
- **Client Precedence:** A client that understands `id-aa-certificationRequestInfoTemplate` MUST process only the template attribute and ignore any accompanying legacy `CsrAttrs` elements.
- **Privacy Enhancement (Section 6.1):** Because the EST server can instruct the client to place a freshly assigned random opaque identifier in the CSR subject or SAN, devices enrolling with an external CA avoid leaking hardware manufacturer serial numbers from their IDevID certificates.

## 5. Implementation Checklist for `developing-today/code`

1. Parse `CsrAttrs` (`SEQUENCE OF AttrOrOID`) preserving strict separation between `id-aa-certificationRequestInfoTemplate` (`1.2.840.113549.1.9.16.2.61`) and legacy elements.
2. When `id-aa-certificationRequestInfoTemplate` is present, ignore legacy `CsrAttrs` entries and enforce the mutual-exclusion constraint between `id-ExtensionReq` and `id-aa-extensionReqTemplate` (`1.2.840.113549.1.9.16.2.62`).
3. Reject malformed legacy `id-ExtensionReq` sets containing duplicate `extnID` values or non-extension attributes such as `macAddress`.
4. Support optional RDN values in `NameTemplate`, optional `subjectPublicKey` in `SubjectPublicKeyInfoTemplate`, and optional `extnValue` in `ExtensionTemplate`.
