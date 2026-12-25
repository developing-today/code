# Research Supplement: RFC 9660 -- The DNS Zone Version (ZONEVERSION) Option

- **Batch**: `21513-b397` (Track E, cells `E526-E528`)
- **Primary Source**: H. Salgado, M. Vergara, and D. Wessels, "The DNS Zone Version (ZONEVERSION) Option," RFC 9660, Proposed Standard, October 2024: <https://www.rfc-editor.org/info/rfc9660/>

## 1. EDNS(0) Wire Format (Option Code 19)

RFC 9660 defines an optional EDNS(0) option (`OPTION-CODE = 19`, mnemonic `ZONEVERSION`) allowing a DNS client to request the version of the authoritative zone that produced a response:

- **Query**: `OPTION-LENGTH` MUST be `0` and `OPTION-DATA` is omitted.
- **Response `OPTION-DATA`**: Contains three fields:
  1. **`LABELCOUNT`** (unsigned 1-octet integer): Number of trailing labels from the original `QNAME` (excluding the terminating null root label) identifying the zone to which `VERSION` applies. The root zone (`.`) uses `LABELCOUNT = 0`. This disambiguates downward referrals and multi-zone answers (e.g., CNAME chains).
  2. **`TYPE`** (unsigned 1-octet integer): Format identifier from the IANA `ZONEVERSION TYPE Values` registry (`0` = `SOA-SERIAL`, `246-254` = Reserved for Private Use, `255` = Reserved).
  3. **`VERSION`** (opaque octet string): Zone version payload.

## 2. `SOA-SERIAL` Type and Authoritative Scope

- **`TYPE = 0` (`SOA-SERIAL`)**: Sets `OPTION-LENGTH` to `6` in responses (1 octet `LABELCOUNT` + 1 octet `TYPE` + 4 octets unsigned 32-bit SOA `SERIAL` copied from RFC 1035 Section 3.3.13).
- **Authoritative-Only Semantics**: `ZONEVERSION` is intended exclusively for authoritative response data; non-authoritative responses (such as cached/forwarded answers) omit the option, and name servers only emit it when the client explicitly requested it in the query.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9660 URL resolves.
