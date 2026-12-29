# Research Supplement: RFC 8200 IPv6 -- 1280-Octet Minimum MTU, Source-Only Fragmentation & PMTUD

- **Batch**: `21513-b126` (`offset-producer-seat`)
- **Track / Cells**: Track B (`B166`-`B168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes IPv6 minimum link MTU, source-only fragmentation rules, overlapping-fragment discard requirements, and ICMPv6 `Packet Too Big` Path MTU Discovery (`PMTUD`) behavior from [RFC 8200: Internet Protocol, Version 6 (IPv6) Specification](https://www.rfc-editor.org/info/rfc8200/), [RFC 8504: IPv6 Node Requirements](https://www.rfc-editor.org/info/rfc8504/), and [RFC 8900: IP Fragmentation Considered Fragile](https://www.rfc-editor.org/info/rfc8900/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 1280-Octet Minimum Link MTU & Source-Only Fragmentation

- **1280-Octet Floor**: RFC 8200 requires every IPv6 link to support an MTU of at least **1280 octets** (compared to 68 octets in IPv4).
- **No In-Network Router Fragmentation**: Unlike IPv4 packets with `DF=0`, **all IPv6 packets are non-fragmentable by intermediate routers**. Only the originating source node may fragment an IPv6 packet using the Fragment extension header.
- **Strict Reassembly Rules (RFC 8200 Section 4.5 / RFC 8504)**:
  - All headers up through the first **Upper-Layer header** MUST fit inside the first fragment.
  - IPv6 nodes MUST NOT create overlapping fragments; if a receiver detects any overlapping fragment during reassembly, the **entire datagram and all constituent fragments MUST be silently discarded** (with no ICMPv6 error sent).
  - RFC 8200 also forbids generating degenerate "atomic" whole-datagram fragments (`Fragment Offset == 0` and `M == 0`) and removed the legacy requirement to attach a Fragment header when an ICMPv6 `Packet Too Big` reports a Next-Hop MTU below 1280.

### 2.2 ICMPv6 `Packet Too Big` (`PTB`) & Fragmentation Fragility (RFC 8900)

- **PMTUD Feedback Loop**: A source starts with its first-hop link MTU; when an oversized IPv6 packet hits a narrower link, the downstream router drops the packet and returns an **ICMPv6 `Packet Too Big` (Type 2, Code 0)** message reporting the outgoing link MTU so the source lowers its PMTU estimate.
- **Middlebox Fragility**: As RFC 8900 documents, firewalls, load balancers, and ECMP routers frequently drop IPv6 fragments or filter ICMPv6 `PTB` messages, creating silent black holes. Transport protocols should size payloads (e.g., TCP MSS clamping or QUIC/UDP DPLPMTUD) to avoid IP-layer fragmentation altogether and fall back to the 1280-octet default when PMTU is unknown.

## 3. Architecture & Operational Guardrails

| Hazard                                              | Root Cause                                                                     | Guardrail                                                                                                                           |
| --------------------------------------------------- | ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| Silent IPv6 connection hangs ("PMTUD black holes")  | Stateless firewalls blocking ICMPv6 Type 2 (`Packet Too Big`) messages         | Always permit ICMPv6 `Packet Too Big` across firewalls/load balancers (with RFC 4443 rate limiting) and enable PLPMTUD/MSS clamping |
| Dropped UDP/DNS-over-IPv6 responses                 | Sending >1280-byte IPv6 UDP datagrams across networks that drop IPv6 fragments | Cap unprobed IPv6 UDP datagram sizes at <=1280 octets (or use TCP / DPLPMTUD) per RFC 8900                                          |
| IDS/firewall evasion via overlapping IPv6 fragments | Legacy reassembly engines accepting overlapping offsets                        | Enforce RFC 8200 silent discard of the entire datagram on any overlapping fragment                                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [RFC 8200: Internet Protocol, Version 6 (IPv6) Specification -- RFC Editor](https://www.rfc-editor.org/info/rfc8200/)
- [RFC 8504: IPv6 Node Requirements -- RFC Editor](https://www.rfc-editor.org/info/rfc8504/)
- [RFC 8900: IP Fragmentation Considered Fragile -- RFC Editor](https://www.rfc-editor.org/info/rfc8900/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent IPv6 connection hangs ("PMTUD black holes") | Stateless firewalls blocking ICMPv6 Type 2 (`Packet Too Big`) messages | Always permit ICMPv6 `Packet Too Big` across firewalls/load balancers (with RFC 4443 rate limiting) and enable PLPMTUD/MSS clamping |
  | Dropped UDP/DNS-over-IPv6 responses | Sending >1280-byte IPv6 UDP datagrams across networks that drop IPv6 fragments | Cap unprobed IPv6 UDP datagram sizes at <=1280 octets (or use TCP / DPLPMTUD) per RFC 8900 |
  | IDS/firewall evasion via overlapping IPv6 fragments | Legacy reassembly engines accepting overlapping offsets | Enforce RFC 8200 silent discard of the entire datagram on any overlapping fragment |
