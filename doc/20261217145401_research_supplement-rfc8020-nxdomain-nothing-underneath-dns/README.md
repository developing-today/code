# RFC 8020: NXDOMAIN -- There Really Is Nothing Underneath

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track E (`E400`-`E402`)
- **Primary Source**:
  - S. Bortzmeyer & S. Huque, _NXDOMAIN: There Really Is Nothing Underneath_, IETF Proposed Standard, RFC 8020 (November 2016; updates RFC 1034 and RFC 2308): https://www.rfc-editor.org/info/rfc8020

## 1. Core Normative Clarification (Updates RFC 1034 & RFC 2308)

RFC 8020 clarifies the tree semantics of DNS `NXDOMAIN` (RCODE 3): when a DNS resolver receives an authoritative `NXDOMAIN` response for a queried domain name `Q`, it means **both `Q` and every descendant domain name underneath `Q` do not exist**.

- **Resolver caching optimization (Section 2)**: Upon caching a valid `NXDOMAIN` for `example.invalid` (subject to the RFC 2308 negative TTL derived from the accompanying SOA record), a recursive resolver SHOULD immediately synthesize `NXDOMAIN` for any subsequent query targeting a subdomain such as `a.b.example.invalid` without sending upstream queries to authoritative servers.
- **Empty Non-Terminals (ENTs)**: Authoritative servers MUST NOT return `NXDOMAIN` for an Empty Non-Terminal (an intermediate node with no RRsets of its own but with existing descendant names); ENTs MUST return `NOERROR` with an empty Answer section (`NODATA`). Returning `NXDOMAIN` for an ENT breaks RFC 8020 resolvers by blackholing the entire subtree beneath that ENT.

## 2. Operational Benefits & Interaction with QNAME Minimization

- **Random-subdomain attack mitigation**: During water-torture / random-label flood attacks (`<rand>.nonexistent.example`), caching `NXDOMAIN` at the parent node lets resolvers answer all descendant queries locally, dramatically reducing upstream authoritative query load and cache pollution.
- **Synergy with RFC 7816 / RFC 9156 (QNAME Minimization)**: When a minimizing resolver walks labels top-down and receives `NXDOMAIN` at an intermediate label, RFC 8020 allows it to stop immediately instead of querying deeper labels.
- **Why the SOA owner name cannot be used (Appendix A)**: The owner name of the returned SOA record identifies the enclosing zone apex, NOT the highest non-existent ancestor; resolvers MUST anchor subtree `NXDOMAIN` caching on the denied QNAME (or DNSSEC NSEC/NSEC3 proof under RFC 8198), never on the SOA owner name.

## 3. Edge Cases & Broken Authoritative Servers (Section 5)

- **Misconfigured authoritative servers**: Legacy load balancers or custom DNS appliances that erroneously return `NXDOMAIN` for Empty Non-Terminals (e.g., returning `NXDOMAIN` for `_tcp.example.com` while `_http._tcp.example.com` exists) violate RFC 1034/8020 and will fail resolution behind RFC 8020-compliant recursive resolvers.
- **CNAME chains**: When a response contains a CNAME chain ending in `NXDOMAIN`, the non-existent name is the final CNAME target, not the original alias owner.

## 4. Verification Checklist for DNS Resolver & Authoritative Specs

- Verify authoritative DNS implementations return `NOERROR`/`NODATA` (never `NXDOMAIN`) for Empty Non-Terminals.
- Confirm recursive negative-cache lookups check ancestor labels up to the zone boundary and respect RFC 2308 SOA negative TTL caps.
- Verify CNAME-to-NXDOMAIN responses cache subtree non-existence only for the terminal target name.
  - S. Bortzmeyer & S. Huque, *NXDOMAIN: There Really Is Nothing Underneath*, IETF Proposed Standard, RFC 8020 (November 2016; updates RFC 1034 and RFC 2308): https://www.rfc-editor.org/info/rfc8020
