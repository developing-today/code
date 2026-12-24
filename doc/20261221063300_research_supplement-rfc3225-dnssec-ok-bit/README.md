# Research Supplement: IETF RFC 3225 -- Indicating Resolver Support of DNSSEC (DO Bit)

- **Track / Slice**: Track E (`E634-E636`)
- **Batch**: `21513-b478` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: D. Conrad, _Indicating Resolver Support of DNSSEC_, IETF RFC 3225, Standards Track, December 2001, `https://www.rfc-editor.org/info/rfc3225/` (updated by RFC 4033 `https://www.rfc-editor.org/info/rfc4033/`, RFC 4034, RFC 4035; EDNS0 flag reference in RFC 6891 `https://www.rfc-editor.org/info/rfc6891/`)

## 1. Motivation and Signaling Problem

Early DNSSEC deployment risked returning large cryptographic resource records (signatures and keys) to stub or recursive resolvers that could not parse them or lacked sufficient UDP buffer space. RFC 3225 defines a lightweight, opt-in per-query signal -- the **DNSSEC OK (DO)** bit -- so a security-aware resolver explicitly advertises its willingness to receive DNSSEC security RRs in responses.

## 2. Wire Placement in the EDNS0 OPT Meta-RR

Rather than consuming scarce bits in the fixed 12-byte DNS header, RFC 3225 places the DO bit inside the 32-bit TTL field of the EDNS0 `OPT` pseudo-record (originally defined in RFC 2671, later standardized in RFC 6891):

| OPT TTL Field Component | Size    | Semantics                                                                                                        |
| ----------------------- | ------- | ---------------------------------------------------------------------------------------------------------------- |
| `EXTENDED-RCODE`        | 8 bits  | Upper 8 bits of extended 12-bit RCODE.                                                                           |
| `VERSION`               | 8 bits  | EDNS version (`0` for EDNS0).                                                                                    |
| `DO` bit (MSB of `Z`)   | 1 bit   | Most significant bit of the 16-bit `Z` flags field (`0x8000`); `1` = DNSSEC OK, `0` = not DNSSEC-aware.          |
| Remaining `Z` bits      | 15 bits | Set to zero by senders and ignored by receivers unless defined by later specifications (RFC 6891 Section 6.1.4). |

## 3. Protocol Behavior and Evolution

- **Query Opt-In**: Setting `DO=1` in the `OPT` meta-RR of a query signals that the client/resolver is prepared to accept DNSSEC records (such as RRSIG, NSEC/NSEC3, and DNSKEY as later codified in RFC 4033, RFC 4034, and RFC 4035).
- **Non-DNSSEC Compatibility**: Resolvers that do not send an `OPT` record or leave `DO=0` avoid receiving unrequested DNSSEC RRs, preventing unnecessary UDP truncation, TCP fallback storms, or legacy parser failures.
- **Relationship to RFC 4033/4034/4035 and RFC 6891**: RFC 4033, RFC 4034, and RFC 4035 updated RFC 3225 when formalizing the modern DNSSECbis protocol suite, and RFC 6891 incorporates the `DO` bit directly into the standard EDNS0 `OPT` flags definition.

## 4. Specification-Generation Relevance

1. **Bitfield Masking Precision**: Representing the 16-bit EDNS0 `Z` flags cleanly with `DO` at the MSB (`0x8000`) and masking/zeroing the remaining 15 reserved bits avoids wire-encoding bugs in DNS codec implementations.
2. **Explicit Capability Negotiation**: Opt-in signaling via an extensible pseudo-record (`OPT`) allows incremental protocol rollouts without breaking legacy UDP clients.
