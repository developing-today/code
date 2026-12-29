# RFC 9815: BGP Link State (BGP-LS) Shortest Path First (SPF) Routing

## 1. Document Metadata

- **Identifier:** RFC 9815
- **Title:** BGP Link State (BGP-LS) Shortest Path First (SPF) Routing
- **Status:** Proposed Standard (July 2025)
- **Authors:** K. Patel, A. Lindem, S. Zandi, W. Henderickx
- **Working Group / Area:** IETF LSVR, Routing (RTG) Area
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc9815/
- **Companion Document:** RFC 9816 (Usage and Applicability in Data Centers)

## 2. Purpose and Architecture

RFC 9815 defines the **BGP-LS-SPF** Subsequent Address Family Identifier (**AFI 16388 / SAFI 80**) so Massively Scaled Data Centers (MSDCs) can run BGP as a single protocol for both underlay and overlay routing while gaining IGP-style link-state efficiency: TCP flow control, no periodic LSDB refreshes, incremental NLRI distribution, ECMP, and fast convergence.

- **Scope:** Applies only to IPv4 and IPv6 unicast underlay routing within a single administrative BGP SPF Routing Domain. Operates in `"ships-in-the-night"` mode alongside standard BGP unicast SAFIs (no implicit redistribution; RECOMMENDED to prioritize BGP-LS-SPF scheduling as the underlay).
- **Peering Models:** Supports (1) single-hop EBGP on every link, (2) direct-node loopback peering with external liveness detection such as BFD (RFC 5880) -- RECOMMENDED over single-hop when parallel links exist, and (3) sparse peering via route reflectors (RFC 4456) or controllers. Optional End-of-RIB (EoR) gating before advertising Link NLRIs prevents transient micro-loops.

## 3. BGP-LS-SPF NLRI and TLV Extensions

Node and Link NLRIs MUST carry `Protocol-ID = 4` (direct); Local and Remote Node Descriptors MUST include BGP Router-ID (TLV 516) and AS Number (TLV 512). Mandatory existing TLVs include IGP Metric (TLV 1095, 4 octets, on Link NLRI) and Prefix Metric (TLV 1155, on Prefix NLRI). Extended BGP message support (RFC 8654) is RECOMMENDED for large BGP-LS Attributes.

### 3.1 Newly Assigned BGP-LS-SPF TLVs

| TLV Type | Name                           | Length   | Purpose and Values                                                                                                                                                                                              |
| :------- | :----------------------------- | :------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `1181`   | Sequence Number                | 8 octets | Mandatory unsigned 64-bit strictly increasing counter per self-originated NLRI (surviving cold restarts via non-volatile wrap/boot count in high 32 bits). Missing TLV 1181 is malformed (`treat-as-withdraw`). |
| `1184`   | SPF Status                     | 1 octet  | Shared across Node, Link, and Prefix NLRIs. Absent means up/reachable/transit-capable. Reserved values (`0`, `255`) are malformed (`treat-as-withdraw`); unknown values are propagated but ignored in SPF.      |
| `1185`   | Address Family Link Descriptor | 1 octet  | SHOULD accompany Link Local/Remote Identifiers (TLV 258) on unnumbered links (`1` = IPv4, `2` = IPv6; `0`/`255` reserved/malformed). Separate TLVs allow dual-stack unnumbered links.                           |

Early-allocated TLVs `1180` (SPF Capability), `1182` (IPv4 Link Prefix Length), and `1183` (IPv6 Link Prefix Length) are deprecated.

### 3.2 SPF Status TLV Values (`TLV 1184`)

- **Node NLRI:** `1` = Node unreachable; `2` = Node does not support transit traffic.
- **Link NLRI:** `1` = Link unreachable.
- **Prefix NLRI:** `1` = Prefix unreachable.

## 4. SPF Decision Process and Dijkstra Calculation

RFC 9815 replaces BGP-4 Decision Process Phases 1--3 for SAFI 80:

1. **Immediate Flooding & NLRI Selection:** Changed NLRIs may be advertised immediately before SPF completes (`MinASOriginationIntervalTimer` does not apply; `MinRouteAdvertisementIntervalTimer` defaults to 5 s). Selection order: (1) self-originated NLRI from a directly connected peer, (2) replacement from the same peer, (3) highest 64-bit Sequence Number TLV, (4) highest BGP Identifier. Standard BGP path attributes (`ORIGIN`, `LOCAL_PREF`, `MULTI_EXIT_DISC`, `MP_REACH_NLRI` Next-Hop) are ignored by SPF; `AS_PATH`/`AS4_PATH` remain for loop detection.
2. **Self-Originated Conflict Handling:** First newer self-originated NLRI triggers immediate sequence bump (+1) and readvertisement; repeated conflicts delay by `BGP_LS_SPF_SELF_READVERTISEMENT_DELAY` (default 5 seconds).
3. **Dijkstra SPF Computation:** Computes shortest-path tree rooted at the local router (cost 0) using `CAN-LIST`, `LSDB`, `Local-RIB`, and `GLOBAL-RIB`, enforcing bidirectional link connectivity (matching numbered interface/neighbor addresses or unnumbered Local/Remote IDs with `0` as remote wildcard), honoring Node/Link/Prefix SPF Status TLVs, merging equal-cost next-hops for ECMP (UCMP out of scope), and optionally dampening via RFC 8405 SPF Back-Off Delay.
4. **Fast Failure Convergence:** Rather than waiting for withdrawals across all paths, originators SHOULD advertise an incremented Sequence Number with `SPF Status = 1` (unreachable) for `LinkStatusDownAdvertise` / `PrefixStatusDownAdvertise` (suggested default 2 seconds) before withdrawing.

## 5. Error Handling, Security, and IANA Considerations

- **Error Handling (RFC 7606):** Malformed BGP-LS-SPF TLVs, missing TLV 1181, missing Link IGP Metric (TLV 1095), or malformed descriptors MUST be handled as `treat-as-withdraw`. NLRIs received without BGP-LS Attributes (attribute discard) MUST NOT be used in SPF. Loss of LSDB synchronization triggers a BGP session reset with NOTIFICATION Error Code `9` (`Loss of LSDB Synchronization`).
- **Security & Operations:** TCP-AO (RFC 5925) is RECOMMENDED to authenticate peers; session/instance isolation for SAFI 80 SHOULD be used to shield the underlay from overlay faults. Inter-domain RPKI/BGPsec (RFC 6811 / RFC 8205) are out of scope for single-domain underlay operation.
- **IANA:** Assigns SAFI `80` (`BGP-LS-SPF`), BGP-LS TLVs `1181`/`1184`/`1185` (deprecating `1180`/`1182`/`1183`), BGP Notification Code `9` (`Loss of LSDB Synchronization`), and three new registries under `BGP Shortest Path First (BGP SPF)` for Node (Expert Review), Link (IETF Review), and Prefix (IETF Review) SPF Status values.
