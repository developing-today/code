# RFC 10001 (BCP 91): Operational Guidelines for DNS Transport in Mixed IPv4/IPv6 Environments

## Metadata

- **RFC:** 10001 (BCP 91)
- **Title:** Operational Guidelines for DNS Transport in Mixed IPv4/IPv6 Environments
- **Status:** Best Current Practice (IETF Stream)
- **Working Group / Area:** DNSOP WG / Operations and Management Area (OPS)
- **Published:** August 2026
- **DOI:** 10.17487/RFC10001
- **Authors:** Momoka Yamamoto (WIDE Project), T. Fiebig (Max-Planck-Institut fuer Informatik)
- **Relations:** Obsoletes RFC 3901
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10001/

## 1. Scope and Purpose

RFC 10001 updates and obsoletes RFC 3901 to establish Best Current Practice (BCP 91) for maintaining a single, unpartitioned global DNS namespace across IPv4-only, IPv6-only, and dual-stack networks. It addresses delegation resilience, path MTU and fragmentation avoidance over UDP and TCP, authoritative server diversity, recursive resolver deployment, and stub resolver configuration.

## 2. Causes of DNS Name Space Partitioning (Section 3)

Single-stack resolvers lose reachability to parts of the DNS tree when any link in the delegation chain lacks transport parity:

1. **Missing A or AAAA records** for authoritative nameserver (`NS`) hostnames.
2. **Missing dual-stack glue records** for in-domain nameservers (RFC 9471).
3. **Missing child-zone A/AAAA records** for in-domain nameservers, causing delegation revalidation failures.
4. **Unresolvable sibling NS zones** when an `NS` hostname lives under a different domain that is only reachable over one address family.
5. **Unresolvable parent zones** lacking dual-stack reachability along the path from the root.
6. **Network and Path Conditions:** Silent Path MTU Discovery (PMTUD) blackholes dropping fragmented UDP packets or oversized TCP segments, broken IPv4 (CGN / RFC 1918 leaks), or broken IPv6 (ULA / NAT64 / 464XLAT misconfigurations).

## 3. Fragmentation Avoidance and Transport Sizing (Sections 3.2, 4.1)

| Transport     | Requirement / Guidance                         | Recommended Payload / MSS Limits                                                                             | Notes                                                                                                                   |
| ------------- | ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| UDP + EDNS(0) | SHOULD follow RFC 9715                         | Upper bound `1400` octets; MAY cap at `1232` octets (DNS Flag Day 2020)                                      | `1232` octets fits IPv6 `1280`-octet minimum MTU without fragmentation; servers MAY set `IPV6_USE_MIN_MTU=1` (RFC 3542) |
| TCP           | MUST be available as fallback (RFC 7766 Sec 5) | RECOMMENDED Sender MSS (`MSS_S`) <= `1388` octets (<= 1448B packet); MAY use `1220` octets (<= 1280B packet) | Prevents silent TCP PMTUD stalls on tunnelled IPv6 and PPPoE paths                                                      |

## 4. Operational Requirements by DNS Role (Section 4)

### 4.1 Authoritative Nameservers (Section 4.1)

- **Minimum Dual-Stack Redundancy:** Every DNS zone MUST be served by **at least two IPv4-reachable** and **at least two IPv6-reachable** authoritative servers. A single dual-stack server counts once toward IPv4 and once toward IPv6.
- **Address Family Parity:** It is RECOMMENDED that every `NS` hostname have both `A` and `AAAA` records.
- **No Cross-Family Delegation Dependency:** Zone delegation MUST NOT depend on resolution over the opposite address family.
- **No IPv4-Embedded IPv6 Addresses:** Authoritative servers MUST NOT use IPv4-embedded IPv6 addresses (RFC 6052 / RFC 4291) to receive queries.
- **Data Consistency:** IPv4 and IPv6 endpoints MUST serve equivalent DNS zone data.

### 4.2 Recursive Resolvers (Section 4.2)

- **Preferred Mode:** Recursive resolvers SHOULD be deployed dual-stack.
- **IPv6-Only Resolvers:** MAY use NAT64 with PREF64 synthesis (RFC 6146 / RFC 8781) to reach IPv4-only authoritative servers, or MAY forward failed queries to a dual-stack recursive resolver.
- **IPv4-Only Resolvers:** MAY forward failed queries to a dual-stack recursive resolver.

### 4.3 Stub Resolvers and Provisioning (Section 4.3)

- **Address Selection:** Stub resolvers SHOULD prioritize resolver addresses in accordance with RFC 6724.
- **PREF64 Exclusion:** Stub resolvers SHOULD NOT use IPv4-embedded IPv6 addresses for recursive resolvers when PREF64 is known.
- **Three-Resolver Cap (glibc and similar clients):** Because many stub resolver libraries cap configured nameservers at 3 entries, operators provisioning more than 3 resolver addresses SHOULD configure either:
  - all addresses from a single address family, OR
  - **exactly 2 addresses from one family and 1 address from the other**, with every listed resolver capable of full dual-stack resolution.

## 5. Security and Capacity Considerations (Section 5)

- **Forwarding Loop Prevention:** Operators MUST NOT configure mutual forwarding between an IPv4-only recursive resolver and an IPv6-only recursive resolver, as doing so creates infinite forwarding loops.
- **Secure PREF64 Discovery:** Deployments using NAT64 MUST securely discover PREF64 in accordance with RFC 9872 to prevent DNS64/NAT64 traffic hijacking.
- **TCP Fallback Capacity:** Tightening EDNS(0) UDP payload limits to `1232` octets increases TCP fallback traffic by an estimated 3% to 5%; operators should monitor TCP connection state and resource budgets accordingly.

## 6. IANA Considerations (Section 6)

RFC 10001 makes no direct IANA registry allocations, but notes that IANA should consider requiring both IPv4 and IPv6 transport availability for authoritative servers during delegation checks.
