# Research Supplement: RFC 8906 DNS Server Failure to Communicate

- **Batch**: `21513-b350` (`code-producer-seat`)
- **Track / Cells**: Track E (`E463`-`E465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Andrews and R. Bellis, _A Common Operational Problem in DNS Servers: Failure to Communicate_, RFC 8906 (BCP 231), September 2020 -- https://www.rfc-editor.org/rfc/rfc8906

## 1. Core Operational Problem: Silent Drops vs. Explicit RCODEs (E463)

RFC 8906 (BCP 231) documents a widespread anti-pattern in authoritative DNS servers, load balancers, and firewalls: **silently dropping** DNS queries that contain unknown RRtypes, unknown opcodes, unknown EDNS0 options, unknown header flags, or higher EDNS versions, instead of returning the standardized error or negative response.

Why silent drops harm the entire DNS ecosystem:

- **Indistinguishable from Packet Loss**: A recursive resolver cannot distinguish a policy drop from network congestion, forcing repeated UDP retransmissions, fallback to TCP, and expensive EDNS0-disable workarounds (e.g., stripping `OPT` records) that add multi-second latency and break DNSSEC (`DO` bit) or DNS Cookies.
- **Ossification of Protocol Extensions**: Because resolvers had to work around broken middleboxes that dropped EDNS0 queries, deploying new RRtypes (`CAA`, `SVCB`, `HTTPS`), new EDNS options (`COOKIE`, `ECS`), and future EDNS versions (`version > 0`) was stalled for years (culminating in DNS Flag Day 2019).

## 2. Mandatory Compliant Responses Matrix (E464)

RFC 8906 Section 3 specifies the exact response an authoritative server MUST return for each edge case rather than dropping the packet:

1. **Unknown / Unsupported RRtype (e.g., `TYPE65534`) at an Existing Owner Name**:
   - Return `NOERROR` (`RCODE = 0`) with an empty Answer section and the zone `SOA` record in the Authority section (`NODATA` response), plus `NSEC`/`NSEC3` if DNSSEC-signed. Never return `NOTIMP`, `FORMERR`, or drop.
2. **EDNS0 Query (`OPT` RR, Version 0) with Unknown EDNS Option Code**:
   - Ignore the unknown EDNS option and reply normally with an `OPT` record (omitting the unknown option). Never return `FORMERR` or drop.
3. **EDNS Query with Unsupported Version (`Version > 0`, e.g., EDNS1)**:
   - Return `BADVERS` (extended `RCODE = 16`, lower 4 bits `0` in header + upper 8 bits `1` in `OPT` record) with `Version = 0` in the response `OPT` record, echoing the Question section.
4. **Unknown / Unimplemented DNS Header Opcode**:
   - Return `NOTIMP` (`RCODE = 4`).
5. **Unknown DNS Header Flags / EDNS Flags (`Z` bits)**:
   - Ignore unknown flags on receipt and clear them (`0`) in the response.
6. **TCP Fallback (`TC = 1`)**:
   - Authoritative servers MUST accept DNS-over-TCP queries on port 53 (RFC 7766); firewalls must not drop TCP/53 packets.

## 3. Compliance Testing and Spec-Gen Invariants (E465)

- **Self-Test Battery (Section 4)**: RFC 8906 provides concrete `dig` verification probes (`+norec +edns=0`, `+edns=1`, `+ednsopt=100`, `+ednsflags=0x80`, `+tcp`, `TYPE1000`) so operators can audit authoritative servers and middleboxes before deployment.
- **Middlebox / Firewall Constraint**: Firewalls inspecting UDP/53 must not reject packets merely because `ARCOUNT >= 1` (`OPT` record), `EDNS > 0`, or an unrecognized `QTYPE` is present.
- **DNS Server Test Targets**:
  1. Verify query for unknown `QTYPE` (e.g., `TYPE65280`) at an existing domain returns `NOERROR` + `SOA` (empty Answer), never timeout/`NOTIMP`/`FORMERR`.
  2. Verify query with `EDNS version = 1` returns `BADVERS` (`RCODE = 16`) with `OPT` version `0`.
  3. Verify query carrying an unknown EDNS option code (`+ednsopt=65001`) succeeds with `NOERROR` and omits the unknown option in the reply.
  4. Verify query with unknown `Z` flag bit returns `NOERROR` with the unknown flag bit cleared (`0`).
- **Primary Source**: M. Andrews and R. Bellis, _A Common Operational Problem in DNS Servers: Failure to Communicate_, RFC 8906 (BCP 231), September 2020 -- https://www.rfc-editor.org/rfc/rfc8906
