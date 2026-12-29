# RFC 10031: Media Access Control (MAC) Addresses in X.509 Certificates

## Metadata

- **RFC:** [RFC 10031](https://www.rfc-editor.org/info/rfc10031/)
- **Title:** Media Access Control (MAC) Addresses in X.509 Certificates
- **Status:** Proposed Standard (IETF Standards Track, LAMPS WG / SEC Area)
- **Published:** August 2026
- **DOI:** `10.17487/RFC10031`
- **Authors:** R. Housley, C. Bonnell, J. Mandel, T. Okubo, M. StJohns
- **Normative References:** RFC 5280 (PKIX Certificate and CRL Profile), RFC 5912 (New ASN.1 Modules for PKIX), ITU-T X.680

## 1. Scope and Purpose

RFC 10031 defines a standardized `otherName` form for carrying IEEE EUI-48 and EUI-64 Media Access Control (MAC) addresses in X.509 certificate `SubjectAltName` (SAN) extensions and constraining them via the `NameConstraints` (NCE) extension in CA certificates.

## 2. OIDs and ASN.1 Module (Sections 3, 5, 6)

- **Other Name Form OID (`id-on-MACAddress`):** `1.3.6.1.5.5.7.8.12` (`{ id-pkix 8 12 }`, decimal `12` in `SMI Security for PKIX Other Name Forms`).
- **ASN.1 Module Identifier (`id-mod-mac-address-other-name-2025`):** `1.3.6.1.5.5.7.0.126` (`{ id-pkix 0 126 }`, decimal `126` in `SMI Security for PKIX Module Identifier`), module name `MACAddressOtherName-2025`.
- **ASN.1 Type Definition:**

```asn1
MACAddress ::= OCTET STRING (SIZE (6 | 8 | 12 | 16))
```

## 3. SubjectAltName Encoding and Issuance Rules (Sections 3.1, 3.3)

- **Binary Big-Endian Representation:**
  - EUI-48: Exactly `6` octets (e.g., `'0024987B1902'H`).
  - EUI-64: Exactly `8` octets (e.g., `'ACDE480011223344'H`).
- **Prohibited Encodings:** Textual strings (colon/hyphen-delimited hex) and wildcard patterns are **not** permitted.
- **Relying-Party Comparison:** A relying party SHALL compare MAC addresses byte-for-byte.
- **CA Issuance Rules:**
  - A CA MUST verify subscriber ownership of the requested MAC address (for example, via IEEE OUI/CID assignments).
  - A CA MUST NOT issue certificates containing the same MAC address to different devices unless those devices legitimately share a Layer 2 interface.
  - Self-signed certificates carrying `id-on-MACAddress` MUST use the address of a physical port on the device.

## 4. Name Constraints Extension (Sections 3.2, 3.4)

### 4.1 Constraint Value and Mask Encoding

`NameConstraints` entries with `id-on-MACAddress` appear only in CA certificates (per RFC 5280 Section 4.2.1.10) and carry a big-endian `value || mask` octet string:

| Address Family | Total Length | Structure                         |
| :------------- | :----------- | :-------------------------------- |
| EUI-48         | `12` octets  | `6-octet value \|\| 6-octet mask` |
| EUI-64         | `16` octets  | `8-octet value \|\| 8-octet mask` |

- **Canonical Zero-Mask Rule:** A CA MUST NOT assert (set to `1`) any bit in `value` whose corresponding bit in `mask` is `0`.
- **Examples:**
  - Universal/unicast EUI-48 constraint (bit 0 = I/G `0x01`, bit 1 = U/L `0x02` both `0`): `'000000000000 030000000000'H`.
  - IANA OUI `00-00-5E` EUI-48 constraint: `'00005E000000 FFFFFF000000'H`.

### 4.2 Matching and Subset Predicates (Sections 3.4.1 - 3.4.2)

- **Name Matches Constraint (`nameMatchesConstraint(n, c)`):**

```text
(2 * n.length == c.length) && (((c.value ^ n.value) & c.mask) == 0)
```

- **Child Constraint Subset of Parent (`childIsSubsetOfParent(c, p)`):**

```text
(c.length == p.length) && ((c.mask & p.mask) == p.mask) && ((c.value & p.mask) == (p.value & p.mask))
```

### 4.3 Certification Path Validation State

- **`initial-permitted-subtrees`:** Contains both the 12-zero-octet EUI-48 wildcard constraint and the 16-zero-octet EUI-64 wildcard constraint.
- **`initial-excluded-subtrees`:** Empty set `{}`.
- **Path Traversal:** As validation descends the certificate chain, `permitted_subtrees` is narrowed by intersection and `excluded_subtrees` is expanded by union.

## 5. Privacy Considerations (Section 4.1)

Static hardware MAC addresses embedded in long-lived certificates enable persistent cross-network device tracking. Deployments SHOULD consider certificate rotation, short-lived certificates, or MAC address randomization where privacy is required.

## 6. Implementation Checklist

- [ ] Register OID `1.3.6.1.5.5.7.8.12` (`id-on-MACAddress`) in X.509 SAN and NameConstraints parsers.
- [ ] Enforce `OCTET STRING` length `6` or `8` in SAN (reject `12`/`16` in SAN and reject `6`/`8` in NCE).
- [ ] Enforce canonical zero-mask check (`(c.value & ~c.mask) == 0`) on CA constraint generation and parsing.
- [ ] Implement `nameMatchesConstraint` and `childIsSubsetOfParent` with `initial-permitted-subtrees` containing 12-zero and 16-zero subtrees.
