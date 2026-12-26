# Track E (E928-E930): BGP-LS SPF Routing Applicability in Data Centers (RFC 9816)

- **Batch**: `21513-b702`
- **Track / Cells**: Track E (`E928-E930`)
- **Primary Source**: [RFC 9816](https://www.rfc-editor.org/info/rfc9816/) -- _Usage and Applicability of BGP Link State (BGP-LS) Shortest Path First (SPF) Routing in Data Centers_ (Informational, July 2025, IETF LSVR Working Group; K. Patel, A. Lindem, S. Zandi, G. Dawra, J. Dong; DOI `10.17487/RFC9816`)
- **Companion Specification**: [RFC 9815](https://www.rfc-editor.org/info/rfc9815/) (_BGP Link State (BGP-LS) Shortest Path First (SPF) Routing_)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

Large-scale data centers commonly interconnect servers in non-blocking multi-stage Clos or Fat Tree topologies realized with Equal-Cost Multipath (ECMP) across tiers (RFC 9816 Section 3). While classical BGP is widely deployed as both underlay and overlay protocol (RFC 7938), its path-vector decision process requires hop-by-hop EBGP peering congruent with the data path and serializes prefix announcements until best-path selection finishes at each intermediate hop (RFC 9816 Section 4).

RFC 9816 provides deployment guidance complementing RFC 9815 by showing how BGP-LS-SPF replaces prefix-based path-vector convergence with link-state SPF computation over BGP-LS Node, Link, and Prefix NLRIs (RFC 9552), preserving a single routing protocol while accelerating underlay convergence and giving controllers unified topology visibility.

## 2. Core Protocol Mechanisms and Deployment Models

### 2.1 BGP-LS-SPF SAFI Coexistence and Precedence

- **Unified underlay and topology feed**: BGP-LS-SPF SAFI (RFC 9815 Section 5.1) carries node, link, and prefix state over hop-by-hop, route-reflector, or controller-based BGP sessions. Controllers learn fabric topology from the same advertisements used for underlay SPF computation rather than requiring an independent IGP or separate BGP-LS feed (RFC 9816 Section 5).
- **Coexistence with other SAFIs**: BGP-LS-SPF coexists with BGP IP Unicast SAFI (RFC 4760) and overlay VPNs (RFC 4364). Routes from each SAFI are evaluated, stored, and announced independently; local policy resolves installation tiebreaks, with BGP-LS-SPF normally taking precedence for underlay next-hop resolution (RFC 9816 Sections 5.1, 5.1.1).
- **Transport security**: Standard BGP transport protections, including TCP-AO (RFC 5925), apply directly to BGP-LS-SPF sessions (RFC 9816 Section 5.1).

### 2.2 Peering Models and Biconnected Graph Heuristic

RFC 9816 Section 5.2 contrasts dense single-hop peering with sparse peering models:

| Peering Model               | Link Liveness                                        | Session Topology                            | Operational Trade-Off                                                   |
| --------------------------- | ---------------------------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------- |
| Dense single-hop (RFC 7938) | BGP session per link (+ optional BFD)                | One session per L3 fabric link              | Simple liveness coupling; high session count on 32/64-way ECMP fabrics  |
| Sparse fabric peering       | BFD (RFC 5880) + LAGs (IEEE 802.1AX)                 | Subset of links forming a biconnected graph | Reduces control-plane sessions while maintaining flooding redundancy    |
| Controller-based multi-hop  | BFD + out-of-band/discovered controller reachability | Multi-hop sessions to 2+ controllers        | Decouples control plane from data path; requires bootstrap reachability |

For sparse peering in Clos fabrics, RFC 9816 Section 5.2.2 defines the **Biconnected Graph Heuristic**:

1. Both endpoints of a link must advertise a Link NLRI before SPF uses the link.
2. Nodes infer fabric direction (northbound toward spine, southbound toward Top-of-Rack, or east-west at the same tier), e.g., by hop distance from identified ToR nodes.
3. Speakers accept passive southbound and east-west sessions, actively maintain **two northbound sessions to distinct routers**, and actively open east-west sessions only if two northbound sessions cannot be established.

### 2.3 Spine/Leaf Policy, Peer Discovery, and Simplified IPv6 Peering

- **Spine/Leaf NLRI filtering**: When spines share a common AS (e.g., AS 64512), leaf nodes can apply EBGP policy to block re-advertisement of Prefix NLRIs whose first AS is the spine AS back to other spines (RFC 9816 Section 5.3). Applying policy yields asymmetric NLRI tables across speakers, so operators must verify loop-free consistency (Section 8).
- **Peer discovery metadata**: Beyond single-hop IPv6 Router Advertisement (RFC 4861) discovery, RFC 9816 Section 5.4 highlights exchanging peer AS, BGP Identifier, cryptographic security capabilities and key chains (RFC 8177), Session Policy Identifiers (grouping ToR vs. leaf-spine parameters), fabric direction, and loopback/controller reachability.
- **IPv6 simplified peering**: Clos nodes can use IPv6 next hops for IPv4 NLRIs (RFC 8950) and link-local-only IPv6 peering (RFC 7404) so neither IPv4 nor global IPv6 interface addresses are required; Link Local/Remote Identifiers must then populate the Link NLRI per RFC 9815 Section 5.2.2 (RFC 9816 Section 5.5.1).

### 2.4 Management Visibility, DCI, Non-Clos Fabrics, and Non-Transit Nodes

- **Topology visibility**: Even without using BGP-SPF for forwarding, controllers can reconstruct fabric graphs from BGP-LS-SPF advertisements for troubleshooting and data-path consistency checks (Section 5.5.2).
- **DCI exclusion**: External Data Center Interconnect gateway sessions typically omit the BGP-LS-SPF SAFI (Section 5.5.3).
- **Non-Clos topologies**: Service provider backbones or irregular graphs can adopt BGP-SPF with dynamic flooding techniques (RFC 9667) instead of the Clos biconnected heuristic (Section 6).
- **Non-transit nodes**: Servers hosting application services or on-host controllers can join the BGP-SPF topology without carrying transit traffic by setting the Node NLRI Attribute SPF Status TLV (Section 7).

## 3. Verification Invariants for `developing-today/code`

For cluster fabric, relay-topology, and underlay/overlay design work in `developing-today/code` (`fleet`, `super`, `atlas`, `id`):

1. **Bidirectional link admission**: Never admit a directed link into shortest-path computation until both endpoints advertise matching Link NLRIs (biconnected validity).
2. **Sparse peering fallback**: Enforce at least two distinct northbound peers before suppressing active east-west peering; trigger east-west session establishment immediately on northbound quorum loss.
3. **Non-transit isolation**: Mark host-resident controllers and application endpoints with non-transit SPF status so they remain directly reachable without ever appearing as intermediate hops in computed paths.
4. **Policy consistency guard**: Whenever prefix or NLRI filtering is enabled per tier, run reachability and loop-freedom checks across resulting per-node routing views before rollout.
