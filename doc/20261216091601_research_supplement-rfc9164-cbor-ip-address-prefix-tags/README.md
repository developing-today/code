# RFC 9164: CBOR Tags for IPv4 and IPv6 Addresses and Prefixes

- **Batch**: `21513-b244` (`code-producer-seat`)
- **Track / Cells**: Track C (`C322`-`C324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Deprecation of Legacy Tags

RFC 9164 (M. Richardson & C. Bormann, December 2021) defines dedicated CBOR tags **52** (IPv4, ASCII `'4'`) and **54** (IPv6, ASCII `'6'`) to represent IP addresses, CIDR prefixes, and interface definitions unambiguously in Concise Binary Object Representation (RFC 8949).

Earlier IANA CBOR tags **260** (distinguishing IPv4, IPv6, and Ethernet MAC addresses solely by byte-string length) and **261** (under-specified map-based prefix format) are deprecated by RFC 9164 for IP addresses and prefixes in favor of tags 52 and 54.

## 2. The Three Wire Forms

Both tag `52` (IPv4) and tag `54` (IPv6) support three distinct forms, disambiguated by the tagged CBOR item type and array element ordering:

| Form                 | CBOR Structure                                                                | Example (Diagnostic Notation)                           | Semantics                                                                                                                                     |
| -------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| **Address Format**   | Single byte string (4 bytes for IPv4, 16 bytes for IPv6)                      | `54(h'20010db81234deedbeefcafefacefeed')`               | Single IP address; implies `/32` (IPv4) or `/128` (IPv6) where a prefix is expected.                                                          |
| **Prefix Format**    | 2-element array: `[prefix_len, truncated_bytes]`                              | `54([48, h'20010db81234'])`                             | CIDR prefix; unsigned integer length comes **first** and trailing zero bytes are omitted from the byte string.                                |
| **Interface Format** | 2- or 3-element array: `[full_addr_bytes, prefix_len_or_null, optional_zone]` | `54([h'fe8000000000020202fffffffe030303', 64, 'eth0'])` | Full-length host address (4 or 16 bytes) **first**, followed by prefix length (or `null` `0xF6` if no prefix), plus optional zone identifier. |

## 3. Zone Identifiers and Disambiguation Rules

- **Element ordering is load-bearing**: Prefix Format (`[uint, bstr]`) and Interface Format (`[bstr, uint/null, ...]`) are distinguished strictly by whether the first array element is an unsigned integer or a byte string.
- **Node-local zone identifiers**: The optional third element in Interface Format represents a zone identifier (RFC 4007 / RFC 4001): an integer denotes an interface index (e.g., `42`), while a text string denotes an interface name (e.g., `'eth0'`). When representing only an address with a zone identifier and no prefix length, the second element is CBOR `null` (`0xF6`).
- **Validation and covert-channel hygiene**: For Prefix Format, unused trailing bits beyond `prefix_len` and trailing zero bytes MUST be stripped; accepting unmasked trailing bits or non-canonical lengths creates a covert channel in raw wire bytes.

## 4. Sources

- RFC 9164: CBOR Tags for IPv4 and IPv6 Addresses and Prefixes: https://www.rfc-editor.org/info/rfc9164/
- IANA CBOR Tags Registry (Tags 52, 54, 260, 261): https://www.iana.org/assignments/cbor-tags
  | Form | CBOR Structure | Example (Diagnostic Notation) | Semantics |
  | --- | --- | --- | --- |
  | **Address Format** | Single byte string (4 bytes for IPv4, 16 bytes for IPv6) | `54(h'20010db81234deedbeefcafefacefeed')` | Single IP address; implies `/32` (IPv4) or `/128` (IPv6) where a prefix is expected. |
  | **Prefix Format** | 2-element array: `[prefix_len, truncated_bytes]` | `54([48, h'20010db81234'])` | CIDR prefix; unsigned integer length comes **first** and trailing zero bytes are omitted from the byte string. |
