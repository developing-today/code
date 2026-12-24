# RFC 4025: DNS IPSECKEY Resource Record

- **Batch**: `21513-b548` (`offset-producer-seat`, Track E: `E727-E729`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement summarizes the wire format, presentation rules, and security considerations of the `IPSECKEY` DNS resource record specified in:

- IETF RFC 4025, _A Method for Storing IPsec Keying Material in DNS_ (M. Richardson, March 2005, Standards Track): `https://www.rfc-editor.org/info/rfc4025/`.

## Purpose and RR Type Registration

- RFC 4025 defines the class-independent `IPSECKEY` resource record with DNS RR type code **45**.
- It replaces sub-type #4 of the obsoleted `KEY` resource record (`RFC 3445`), decoupling IPsec keying material from DNSSEC zone keys.
- Multiple `IPSECKEY` RRs may be published at the same owner name to represent multiple security gateways or to support overlapping keys during key rollover.

## RDATA Wire and Presentation Format

An `IPSECKEY` RDATA payload consists of five ordered fields:

| Field          | Wire Representation                                      | Semantics and Constraints                                                                                                                                                               |
| -------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `precedence`   | 1-octet unsigned integer                                 | Interpreted like MX `PREFERENCE` (RFC 1035 Section 3.3.9): lower values are attempted first; ties are ordered non-deterministically.                                                    |
| `gateway type` | 1-octet unsigned integer                                 | `0` = no gateway present; `1` = 4-byte (32-bit) IPv4 address in network byte order; `2` = 16-byte (128-bit) IPv6 address; `3` = wire-encoded domain name.                               |
| `algorithm`    | 1-octet unsigned integer                                 | Public key algorithm identifier; RFC 4025 defines numeric values with no presentation mnemonics.                                                                                        |
| `gateway`      | Variable (per `gateway type`)                            | REQUIRED field in presentation format; MUST be `.` when `gateway type` is `0`.                                                                                                          |
| `public key`   | Optional Base64 block (presentation) / raw octets (wire) | OPTIONAL; presentation allows whitespace inside the Base64 block. If absent, construed as 0 octets. No RSA key length limit beyond the 2-octet (65,535-octet) DNS RDATA length ceiling. |

## Security Considerations (RFC 4025 Section 4.1)

- Without cryptographic validation via DNSSEC, an active network attacker can forge or modify `IPSECKEY` responses, substituting attacker-controlled public keys (enabling man-in-the-middle interception) or corrupting keying material with garbage (causing denial of service).
- Consequently, RFC 4025 strongly recommends DNSSEC validation before trusting `IPSECKEY` records for automated IPsec tunnel establishment.

## Implementation Notes for DNS Parsers and Validators

- **Strict gateway-type coupling**: Parsers must validate that `gateway type` `0` pairs with an empty wire gateway (`.` in zone files), `1` with exactly 4 octets, `2` with exactly 16 octets, and `3` with a valid uncompressed wire-encoded domain name.
- **Empty key handling**: A zero-length `public key` field is syntactically legal and must not be rejected during RDATA parsing; higher-layer IPsec consumers decide policy when no key is supplied.
- **Rollover and fallback**: Clients iterating over an `IPSECKEY` RRset should sort ascending by `precedence` and randomize or round-robin among equal-precedence records.
