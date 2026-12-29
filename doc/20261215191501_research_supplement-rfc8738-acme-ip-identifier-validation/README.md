# Research Supplement: RFC 8738 ACME IP Identifier Validation Extension

- **Batch**: `21513-b219` (`code-producer-seat`)
- **Track / Tasks**: Track B (`B289`, `B290`, `B291`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - IETF RFC 8738, _Automated Certificate Management Environment (ACME) IP Identifier Validation Extension_, R.B. Shoemaker, Standards Track, February 2020 (DOI `10.17487/RFC8738`): https://www.rfc-editor.org/info/rfc8738/

## 1. The `ip` Identifier Type and Canonical Formatting (B289)

Base ACME (RFC 8555) defines only the `"dns"` identifier type for fully qualified domain names. RFC 8738 extends ACME so servers can validate control over IPv4 and IPv6 addresses for X.509 IP Subject Alternative Name (SAN) issuance by introducing the `"ip"` identifier type:

```json
{ "type": "ip", "value": "2001:db8::1" }
```

### Canonical Textual Rules

- **IPv4**: The `value` field MUST use the textual representation defined in RFC 1123 Section 2.1 (dotted-quad notation).
- **IPv6**: The `value` field MUST use the canonical textual representation defined in RFC 5952 Section 4 (lowercase hex, zero compression per RFC 5952 rules).

## 2. Supported Challenges and DNS-Step Omission (B290)

RFC 8738 enables IP identifier validation using two existing ACME challenge types:

| Challenge     | Base Specification   | Key Modification for `"ip"` Identifiers                                                                               |
| :------------ | :------------------- | :-------------------------------------------------------------------------------------------------------------------- |
| `http-01`     | RFC 8555 Section 8.3 | Skip initial DNS resolution; connect directly to the IP in `value` and set the HTTP `Host` header to that IP address. |
| `tls-alpn-01` | RFC 8737 Section 3   | Skip initial DNS resolution; connect directly to the IP in `value` and validate control via TLS-ALPN (`acme-tls/1`).  |

In both challenges, the initial DNS resolution step MUST be skipped, and the validation target IP address MUST be taken verbatim from the identifier's `value` field.

## 3. HTTP Challenge `Host` Header and Operational Rules (B291)

- For `http-01` against an `"ip"` identifier, the ACME validation server MUST set the HTTP `Host` header field to the IP address being validated (formatted per RFC 7230, using RFC 1123 Section 2.1 for IPv4 and RFC 5952 Section 4 for IPv6).
- Because IPv6 literals in HTTP `Host` headers follow RFC 7230 IP-literal syntax (bracketed `[2001:db8::1]`), reverse proxies and ACME responders serving `/.well-known/acme-challenge/` for IP identifiers must match literal IP hosts rather than assuming a DNS `Host` header.

## 4. Implementation Checklist for Spec-Gen Tooling

- Normalize IPv6 identifiers to RFC 5952 Section 4 canonical form before creating ACME orders or comparing authorization identifiers.
- Bypass DNS lookup paths when dispatching `http-01` or `tls-alpn-01` validators for `type: "ip"` authorizations.
- Reject `dns-01` challenge selection for `"ip"` identifiers since RFC 8738 restricts IP validation to `http-01` and `tls-alpn-01`.
