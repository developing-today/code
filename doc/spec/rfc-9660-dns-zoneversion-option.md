# RFC 9660: The DNS Zone Version (ZONEVERSION) Option

## Document Metadata

| Field                | Value                                                                    |
| -------------------- | ------------------------------------------------------------------------ |
| RFC Number           | RFC 9660                                                                 |
| Title                | The DNS Zone Version (ZONEVERSION) Option                                |
| Category             | Standards Track (Proposed Standard)                                      |
| Published            | October 2024                                                             |
| Authors              | H. Salgado (NIC Chile), M. Vergara (DigitalOcean), D. Wessels (Verisign) |
| Working Group / Area | Domain Name System Operations (DNSOP) / Operations and Management (OPS)  |
| Stream               | IETF                                                                     |
| DOI                  | 10.17487/RFC9660                                                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9660/                                 |

## 1. Overview and Scope

RFC 9660 defines the `ZONEVERSION` EDNS(0) option (Option Code `19`), allowing DNS clients to request -- and authoritative DNS servers to return -- a token identifying the version of the zone from which a response was generated, atomically in the same DNS message.

In loosely coherent DNS deployments using IP anycast (RFC 4786) or load-balanced backends, separate `SOA` queries may hit different replicas than the query being debugged. Analogous to `NSID` (RFC 5001), `ZONEVERSION` couples the DNS answer with its zone version in one round trip. The option is optional to implement, applies only to authoritative response data, and is strictly hop-to-hop (non-transitive).

## 2. Wire and Presentation Format (Section 2)

- **EDNS(0) `OPTION-CODE`**: `19` (`ZONEVERSION`).
- **Queries**: `OPTION-LENGTH` MUST be `0`, and `OPTION-DATA` is omitted.
- **Responses**: `OPTION-LENGTH` equals the length in octets of `OPTION-DATA`, which contains three fields:
  1. **`LABELCOUNT` (1 octet, unsigned)**: Number of trailing labels from the original `QNAME` identifying the enclosing zone (MUST NOT count the terminating root label; MUST be `<=` the label count of the original `QNAME`; Root zone `.` uses `0`). Disambiguates parent vs. child zones in downward referrals and multi-zone CNAME chains.
  2. **`TYPE` (1 octet, unsigned)**: Format/semantics identifier for `VERSION`.
  3. **`VERSION` (variable-length opaque octets)**: Zone version payload.

## 3. Initiator and Responder Processing (Section 3)

- **Initiators**:
  - MAY include an empty `ZONEVERSION` option (`OPTION-LENGTH = 0`) in queries to authoritative servers; SHOULD NOT send it to non-authoritative servers.
  - MUST NOT include more than one `ZONEVERSION` option in a query.
- **Responders**:
  - Include `ZONEVERSION` only if the server understands the option, received it in the query, is authoritative for one or more enclosing zones of the original `QNAME`, and chooses to honor it; otherwise MUST NOT include it.
  - MAY include multiple `ZONEVERSION` options if supporting multiple `TYPE`s or multiple enclosing zones, but MUST NOT include more than one option for the same `(TYPE, LABELCOUNT)` pair.
  - Should include `ZONEVERSION` on applicable **downward referrals** (referring zone version, even with `AA=0`), **`NXDOMAIN`**, **`NODATA`**, and authoritative **`SERVFAIL`** responses.
- **Invalid queries (Section 3.2.1)**: A server understanding `ZONEVERSION` MUST return `FORMERR` if `OPTION-LENGTH != 0` or if more than one `ZONEVERSION` option is present in the query.
- **Non-transitive (Section 3.2.2)**: Name servers MUST NOT copy `ZONEVERSION` from an incoming query into an upstream query, and MUST NOT return `ZONEVERSION` to a client that did not request it.

## 4. `SOA-SERIAL` Type (Section 4)

The sole `ZONEVERSION` type defined by RFC 9660 is `SOA-SERIAL`:

| Field                       | Normative Value                                                            |
| --------------------------- | -------------------------------------------------------------------------- |
| `TYPE`                      | `0`                                                                        |
| Mnemonic                    | `SOA-SERIAL`                                                               |
| `OPTION-LENGTH` in response | MUST be `6` (1-byte `LABELCOUNT` + 1-byte `TYPE` + 4-byte `VERSION`)       |
| `VERSION`                   | Copy of the unsigned 32-bit `SOA` `SERIAL` field (RFC 1035 Section 3.3.13) |
| Presentation Format         | `SOA-SERIAL` + unsigned decimal integer                                    |

Servers whose zones are synchronized via mechanisms where `SOA` `SERIAL` is not meaningful SHOULD NOT include `TYPE=0` (`SOA-SERIAL`).

## 5. Security Considerations (Section 7)

- EDNS(0) OPT data is not covered by DNSSEC `RRSIG` records; an on-path attacker on an unencrypted transport can tamper with `ZONEVERSION`. Use encrypted/authenticated transport, `TSIG` (RFC 8945), or `SIG(0)` (RFC 2931) when integrity is required.
- `SOA-SERIAL` discloses no private information because `SOA` `SERIAL` is already public.
- `ZONEVERSION` correlates a single answer with a zone version for diagnostics; it does not verify whole-zone integrity (use `ZONEMD`, RFC 8976, for zone-wide digests).

## 6. IANA Considerations (Section 6)

1. **DNS EDNS0 Option Codes (OPT)**: Code `19` = `ZONEVERSION` (Standard, RFC 9660).
2. **New Registry -- `ZONEVERSION TYPE Values`** (under `Domain Name System (DNS) Parameters`, IETF change controller):
   - `0`: `SOA-SERIAL` (RFC 9660)
   - `1-245`: Unassigned (`Specification Required`, RFC 8126; designated expert responds within 10 business days; uppercase ASCII mnemonic max 15 chars)
   - `246-254`: Reserved for Private Use (RFC 9660)
   - `255`: Reserved (RFC 9660)
