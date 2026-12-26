# RFC 9815 Living Specification: BGP Link State (BGP-LS) Shortest Path First (SPF) Routing

- **Batch / Track**: `21513-b701` / Track D (`D928-D930`)
- **Primary Source**: [RFC 9815](https://www.rfc-editor.org/info/rfc9815/) -- _BGP Link State (BGP-LS) Shortest Path First (SPF) Routing_ (IETF Standards Track, Proposed Standard, July 2025; K. Patel, A. Lindem, S. Zandi, W. Henderickx; LSVR WG, RTG Area; DOI `10.17487/RFC9815`)
- **Builds On**: BGP-4 (RFC 4271), Multiprotocol BGP (RFC 4760), BGP-LS (RFC 9552), Revised Error Handling (RFC 7606), SPF Back-Off (RFC 8405), Extended BGP Messages (RFC 8654)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Motivation

RFC 9815 defines **BGP-LS-SPF** (`AFI 16388 / SAFI 80`), replacing BGP's standard path-vector Decision Process with a Dijkstra Shortest Path First (SPF) calculation over BGP-LS Node, Link, and Prefix NLRIs for IPv4 and IPv6 underlay routing inside a single administrative domain (such as Massively Scaled Data Centers, MSDCs).

- **Hybrid Advantages**: Retains TCP flow control, incremental NLRI propagation (no periodic LSDB refresh), and sparse route-reflector/controller peering models while delivering full topology visibility for ECMP, fast link/prefix failure convergence, and Loop-Free Alternatives (LFAs).
- **Peering Models**: Supports single-hop EBGP on direct links, directly connected loopback peering with BFD liveness (RECOMMENDED over single-hop for parallel links), and sparse route-reflector/controller topologies, optionally gating Link NLRI advertisement on End-of-RIB (EoR) markers.

## 2. Protocol Extensions, TLVs, and IANA Assignments

| Registry / Component          | Code Point                  | Semantics                                                                                                                     |
| ----------------------------- | --------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| SAFI Values                   | `80` (`BGP-LS-SPF`)         | Negotiated via MP-BGP Capability (`AFI 16388 / SAFI 80`); Protocol-ID MUST be `4` (Direct) for Node/Link NLRIs                |
| BGP-LS NLRI / Attribute TLV   | `1181` (Sequence Number)    | Mandatory 64-bit strictly increasing sequence number (persisted across restarts); missing => `treat-as-withdraw`              |
| BGP-LS NLRI / Attribute TLV   | `1184` (SPF Status)         | 1-octet status: Node (`1`=unreachable, `2`=no-transit), Link (`1`=unreachable), Prefix (`1`=unreachable); `0`/`255` malformed |
| BGP-LS NLRI / Attribute TLV   | `1185` (AF Link Descriptor) | 1-octet AF for unnumbered links (`1`=IPv4, `2`=IPv6); required for unnumbered links to enter SPF                              |
| Deprecated Early TLVs         | `1180`, `1182`, `1183`      | SPF Capability, IPv4/IPv6 Link Prefix Length -- deprecated                                                                    |
| BGP Error (Notification) Code | `9`                         | `Loss of LSDB Synchronization` (triggers session reset when LSDB sync is lost)                                                |

## 3. SPF Decision Process, Convergence, and Error Handling

1. **NLRI Selection (Section 6.1)**: Prefers (a) self-originated NLRI from a directly connected peer (handles cold-start sequence loss), (b) replacement from the same peer, (c) highest 64-bit `Sequence Number` TLV, then (d) numerically larger BGP Identifier. Ignores `ORIGIN`, `MULTI_EXIT_DISC`, and `LOCAL_PREF`; preserves `AS_PATH`/`AS4_PATH` for loop detection only.
2. **Dijkstra Computation (Section 6.3)**: Computes dual-stack shortest-path trees using Link IGP Metric (TLV `1095`, 4 octets, mandatory) and Prefix Metric (TLV `1155`, mandatory), enforcing bidirectional link matching (matching subnet addresses for numbered links, or matching AF + Local/Remote Link IDs with `0` wildcard for unnumbered links) and merging equal-cost next-hops for ECMP.
3. **Fast Failure Convergence**: Rather than waiting for every copy of a withdrawn NLRI to drain, originators advertise a higher-sequence NLRI carrying `SPF Status = 1` (down/unreachable) for `LinkStatusDownAdvertise` / `PrefixStatusDownAdvertise` (default `2 s`) before withdrawing. Self-originated collisions after the first recovery are dampened by `BGP_LS_SPF_SELF_READVERTISEMENT_DELAY` (default `5 s`).
4. **Error Handling & Isolation**: Malformed SPF Status, AF Link Descriptor, Metric, or Sequence Number TLVs MUST be handled via RFC 7606 `treat-as-withdraw`. Sessions SHOULD be authenticated with TCP-AO (RFC 5925) and isolated from overlay BGP AFI/SAFIs via separate BGP instances or sessions.

## 4. Platform Mapping

- **Mapping to `developing-today/code`**: Directly informs deterministic link-state topology convergence in `fleet` and `id-sync` mesh overlays: strictly increasing 64-bit version/sequence counters with reboot persistence, explicit two-way adjacency verification before routing through a peer, explicit unreachable-status tombstones prior to withdrawal for rapid convergence, and RFC 8405 exponential back-off scheduling.
