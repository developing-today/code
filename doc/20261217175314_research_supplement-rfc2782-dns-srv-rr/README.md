# RFC 2782: A DNS RR for Specifying the Location of Services (DNS SRV)

- **Track / Cells**: Track E (`E409`, `E410`, `E411`)
- **Batch**: `21513-b309`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.rfc-editor.org/info/rfc2782/

## Specification Metadata

- **Published**: February 2000 (A. Gulbrandsen, P. Vixie, L. Esibov), Standards Track
- **Obsoletes**: RFC 2052 (clarifying the `Weight` selection algorithm)
- **IANA RR Type**: `33` (`SRV`), in DNS Class `IN`

## Record Format and Owner Name

```text
_Service._Proto.Name.  TTL  IN  SRV  Priority  Weight  Port  Target
```

- **`_Service` and `_Proto`**: Underscore-prefixed symbolic service name and transport protocol (typically `_tcp` or `_udp`), both case-insensitive. Underscores prevent collisions with ordinary hostnames.
- **`Priority` (16-bit unsigned, `0..65535`)**: Lower numeric values represent **higher preference**. Clients MUST try reachable targets in ascending `Priority` order.
- **`Weight` (16-bit unsigned, `0..65535`)**: Relative selection weight among records sharing the **same** `Priority`. Larger weights receive proportionately higher selection probability.
- **`Port` (16-bit unsigned, `0..65535`)**: TCP or UDP port on the target host where the service listens (removing hard dependency on default well-known ports).
- **`Target`**: Canonical FQDN of the host providing the service.
  - **No aliases**: `Target` MUST have one or more `A`/`AAAA` address records and MUST NOT point to a `CNAME` alias (per RFC 1034 / RFC 2181).
  - **Explicit service absence (`.` root target)**: If a response contains precisely one `SRV` record whose `Target` is `.` (the root domain), the client MUST immediately abort -- the domain explicitly declares that this service is not available.

## Client Selection Procedure

1. Query `QNAME=_service._proto.<name>`, `QCLASS=IN`, `QTYPE=SRV`.
2. If `NOERROR` with `ANCOUNT > 0` and a single `SRV` record has `Target = "."`, abort immediately without falling back to `A`/`AAAA` on `<name>`.
3. Group returned `SRV` records by ascending `Priority`.
4. Within each `Priority` tier, order targets using the cumulative-sum weighted random selection algorithm (adapted from Dan Bernstein): compute running sums of `Weight` across remaining unordered records in the tier, pick a uniform random integer in `[0, sum]`, select the first record whose running sum is `>=` the draw, remove it, and repeat until the tier is ordered.
5. Resolve `A`/`AAAA` for each `Target` (preferring addresses already provided in the Additional Data section) and attempt connections in the resulting order.

## Security Considerations

- Because `SRV` supplies both target hostnames and port numbers, spoofed DNS responses can redirect clients to unauthorized hosts or ports; pair with DNSSEC or transport-layer server identity verification (TLS certificate hostname matching against the queried service domain).
