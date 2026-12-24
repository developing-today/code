# RFC 6763: DNS-Based Service Discovery (DNS-SD)

- **Track / Cells**: Track E (`E406`, `E407`, `E408`)
- **Batch**: `21513-b307`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/rfc/rfc6763.html

## Specification Metadata

- **Published**: February 2013 (S. Cheshire, M. Krochmal), Standards Track
- **Design Principle**: Introduces zero new DNS opcodes, response codes, or resource record types; layers structured service discovery conventions over standard `PTR`, `SRV`, and `TXT` records, compatible with both unicast DNS and Multicast DNS (RFC 6762).

## Three-Record Discovery Hierarchy

A **Service Instance Name** has the three-part form `<Instance>.<Service>.<Domain>`:

- **`<Instance>` (Section 4.1.1)**: User-friendly Net-Unicode (RFC 5198) label (up to 63 octets; spaces and punctuation allowed). Clients should persist the full Service Instance Name rather than resolved IP/port so connections survive address or port changes.
- **`<Service>` (Section 4.1.2)**: Two underscore-prefixed labels: application service name followed by `_tcp` (for TCP protocols) or `_udp` (for all non-TCP protocols).
- **`<Domain>` (Section 4.1.3)**: DNS subdomain (`local.` for mDNS or any unicast DNS zone).

Resolution proceeds in two logical steps (often collapsed into one round trip via Additional-section packing per Section 12):

1. **Browse (`PTR`)**: Client queries `PTR` for `<Service>.<Domain>`, receiving zero or more `<Instance>.<Service>.<Domain>` targets.
2. **Resolve (`SRV` + `TXT`)**: Client resolves `SRV` (target host, port, priority, weight) and `TXT` (key/value metadata) at `<Instance>.<Service>.<Domain>`, then resolves `A`/`AAAA` for the `SRV` target host.

## DNS-SD `TXT` Record Rules (Section 6)

- **Size guidance (Section 6.2)**: Typical DNS-SD `TXT` records should stay at 200 bytes or less (exceeding ~1300 bytes is discouraged to avoid UDP fragmentation).
- **Empty record equivalence (Section 6.1)**: Implementations MUST NOT emit a zero-length `TXT` record; clients MUST treat a single zero-length string (`0x00`), an illegal zero-length `TXT` record, and an absent `TXT` record as equivalent.
- **Key rules (Section 6.4)**: Keys MUST be at least 1 character (strings starting with `=` MUST be silently ignored) and SHOULD be 9 characters or fewer. Keys are case-insensitive; unrecognized keys MUST be ignored for forward compatibility (`txtvers=1` convention).

## Subtypes, Service Type Enumeration, and Domain Enumeration

- **Selective Instance Enumeration / Subtypes (Section 7.1)**: Clients narrow browses by querying `PTR` for `<Sub>._sub.<Service>.<Domain>` (e.g., `_printer._sub._http._tcp.<Domain>`).
- **Service Type Enumeration (Section 9)**: Diagnostic/management meta-query `PTR` for `_services._dns-sd._udp.<Domain>` returns all advertised `<Service>.<Domain>` types in that domain.
- **Domain Enumeration (Section 11)**: Five reserved `PTR` names under `_dns-sd._udp.<domain>` bootstrap wide-area unicast discovery: `b` (browse domains), `db` (default browse), `r` (registration domains), `dr` (default registration), and `lb` (legacy browse).
