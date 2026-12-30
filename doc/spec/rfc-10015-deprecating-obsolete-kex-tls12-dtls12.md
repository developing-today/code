# RFC 10015: Deprecating Obsolete Key Exchange Methods in TLS 1.2 and DTLS 1.2

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10015/
- **RFC Number**: 10015
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: TLS / SEC (Security)
- **Publication Date**: July 2026
- **DOI**: 10.17487/RFC10015
- **Author**: N. Aviram
- **Updates**: RFCs 4162, 4279, 4346, 4785, 5246, 5288, 5289, 5469, 5487, 5932, 6209, 6347, 6367, 6655, 7905, 8422, and 9325 (BCP 195)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Version Boundaries

RFC 10015 deprecates obsolete key exchange (KEX) mechanisms specifically in
**TLS 1.2** and **DTLS 1.2**:

- TLS 1.0 and DTLS 1.0 / TLS 1.1 are already deprecated by RFC 8996.
- **TLS 1.3 and DTLS 1.3 are unaffected**; (D)TLS 1.3 peers MAY continue to
  offer Finite Field Diffie-Hellman Ephemeral (FFDHE) named groups per RFC
  9846 and RFC 9147 because (D)TLS 1.3 provides proper group negotiation and
  key-schedule protections.

## 2. Normative Requirements and Updates to RFC 9325 (Sections 2-4, 6)

RFC 10015 updates RFC 9325 (BCP 195) Section 4.1 (summarized in RFC 10015
Table 6) with the following requirements for (D)TLS 1.2 implementations:

| KEX Category / Identifier                                                                                                 | RFC 10015 Table | RFC 9325 Prior Status | RFC 10015 Normative Rule                                               | Primary Security Rationale                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------- | --------------- | --------------------- | ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Non-ephemeral FFDH (`TLS_DH_*`)                                                                                           | Table 1         | SHOULD NOT            | Clients **MUST NOT** offer; servers **MUST NOT** select.               | No forward secrecy; vulnerable to Raccoon timing side-channel attack.                                                   |
| Non-ephemeral ECDH (`TLS_ECDH_*`)                                                                                         | Table 2         | SHOULD NOT            | Clients **SHOULD NOT** offer; servers **SHOULD NOT** select.           | Vulnerable to invalid-curve, side-channel (MAY4), and fault (PARIS256) attacks on static key reuse.                     |
| Ephemeral FFDH (`TLS_DHE_*`, `TLS_PSK_DHE_*`)                                                                             | Table 3         | SHOULD NOT            | Clients **MUST NOT** offer; servers **MUST NOT** select in (D)TLS 1.2. | Lacks mandatory group negotiation; custom/small-subgroup risks; 1024-bit Logjam / DLOG795 margin; Raccoon on key reuse. |
| Static RSA (`TLS_RSA_*`, `TLS_RSA_PSK_*`)                                                                                 | Table 4         | SHOULD NOT            | Clients **MUST NOT** offer; servers **MUST NOT** select.               | No forward secrecy; Bleichenbacher / ROBOT / DROWN oracle families; cross-protocol key reuse.                           |
| Fixed DH `ClientCertificateType` (`rsa_fixed_dh (3)`, `dss_fixed_dh (4)`, `rsa_fixed_ecdh (65)`, `ecdsa_fixed_ecdh (66)`) | Table 5         | Unspecified           | Clients **SHOULD NOT** use; servers **SHOULD NOT** accept.             | Exposes static DH/ECDH client keys to reuse attacks without forward secrecy.                                            |

## 3. Recommended (D)TLS 1.2 Path Forward

When (D)TLS 1.2 must remain enabled for interoperability, implementations
should negotiate ephemeral Elliptic Curve Diffie-Hellman (`TLS_ECDHE_*`)
cipher suites with modern AEAD algorithms (or migrate directly to TLS 1.3 /
DTLS 1.3).

## 4. IANA Considerations (Sections 5 and 7)

IANA updates two TLS registries by setting the `"Recommended"` column to
`"D"` (Deprecated, per RFC 9847) and appending RFC 10015 to the `"Reference"`
column:

1. **TLS Cipher Suites** registry: all cipher suites listed in RFC 10015
   Tables 1 through 4 (`TLS_DH_*`, `TLS_ECDH_*`, `TLS_DHE_*`, `TLS_PSK_DHE_*`,
   `TLS_RSA_*`, `TLS_RSA_PSK_*`).
2. **TLS ClientCertificateType Identifiers** registry: the four fixed-DH
   identifiers in Table 5 (`rsa_fixed_dh` = 3, `dss_fixed_dh` = 4,
   `rsa_fixed_ecdh` = 65, `ecdsa_fixed_ecdh` = 66).

## 5. Implementation Checklist for `developing-today/code`

1. Remove `TLS_RSA_*`, `TLS_RSA_PSK_*`, `TLS_DH_*`, `TLS_DHE_*`, and
   `TLS_PSK_DHE_*` from default (D)TLS 1.2 client offers and server cipher
   selection lists (hard `MUST NOT` enforcement).
2. Disable `TLS_ECDH_*` cipher suites and fixed-DH `ClientCertificateType`
   values (`3`, `4`, `65`, `66`) by default (`SHOULD NOT`).
3. Keep (D)TLS 1.3 FFDHE named-group support governed independently per RFC
   9846 and RFC 9147.
4. Add policy-audit checks flagging deprecated `"D"` cipher suites in TLS 1.2
   profiles and server configurations.
