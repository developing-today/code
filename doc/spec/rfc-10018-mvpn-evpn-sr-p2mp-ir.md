# RFC 10018: Multicast and Ethernet VPN with Segment Routing P2MP and Ingress Replication

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10018/
- **RFC Number**: 10018
- **Category**: Standards Track (Proposed Standard)
- **Working Group / Area**: BESS (BGP Enabled ServiceS) / RTG (Routing)
- **Publication Date**: August 2026
- **DOI**: 10.17487/RFC10018
- **Authors**: R. Parekh (Ed., Arrcus), D. Voyer (Ed., Cisco), C. Filsfils (Cisco), H. Bidgoli (Nokia), Z. Zhang (Juniper)
- **Updates**: RFC 6514 (BGP MVPN Encodings/Procedures), RFC 7988 (Ingress Replication Tunnels in MVPN)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Architecture Overview (Sections 1-2)

RFC 10018 specifies BGP encodings and auto-discovery (A-D) procedures to
instantiate Provider Tunnels (P-tunnels) for BGP/MPLS IP Multicast VPNs
(MVPN) and Ethernet VPNs (EVPN) in Segment Routing (SR-MPLS and SRv6) domains
using either:

1. **SR Point-to-Multipoint (P2MP) Policy P-tunnels** (RFC 9960), realized via
   controller-computed P2MP Tree Instances (PTIs) stitched from Replication
   segments (RFC 9524) and identified in the data plane by a `Tree-SID`.
2. **Ingress Replication (IR) over SR-MPLS or SRv6** with optional per-egress
   Service Level Agreements (SLAs) steered via SR-TE Policies (RFC 9256).

PIM auto-discovery, customer BIDIR-PIM, and Inter-AS/Inter-Region EVPN
segmentation (RFC 9572) with SR P2MP are outside scope.

## 2. SRv6 Multicast Endpoint Behaviors (Section 3.1)

RFC 10018 defines three SRv6 Endpoint behaviors for MVPN Multicast Service
SIDs (mirroring `End.DT4`/`End.DT6` in RFC 8986, but looking up in multicast
routing tables):

| Code Point | Hex      | Behavior     | Allowed AFI/SAFI A-D Routes                |
| ---------- | -------- | ------------ | ------------------------------------------ |
| `76`       | `0x004C` | `End.DTMC4`  | `1/129` (MVPN-IPv4) only                   |
| `77`       | `0x004D` | `End.DTMC6`  | `2/129` (MVPN-IPv6) only                   |
| `78`       | `0x004E` | `End.DTMC46` | `1/129` (MVPN-IPv4) or `2/129` (MVPN-IPv6) |

## 3. PMSI Tunnel Attribute (PTA) for SR P2MP P-Tunnels (Sections 3.2, 4.1)

- **Tunnel Types** (IANA PMSI Tunnel Types registry):
  - `0x0C`: SR-MPLS P2MP Tree
  - `0x0D`: SRv6 P2MP Tree
- **Tunnel Identifier**: Encodes SR P2MP Policy `<Root, Tree-ID>` in exact
  wire order: 32-bit unsigned `Tree-ID` followed by `Root` IPv4 or IPv6
  address (address family inferred from PTA length).
- **Flags**: Ingress PE MUST set the `"Leaf Information Required"` flag when
  originating Inter-AS I-PMSI or S-PMSI A-D routes (MVPN) or S-PMSI A-D
  routes (EVPN) with an SR P2MP PTA; egress PEs MUST originate and withdraw
  corresponding Leaf A-D routes.
- **Context Labels / SIDs**:
  - **Non-shared SR-MPLS P2MP**: MPLS Label = `0`; `Tree-SID` alone
    identifies the MVPN/EVI.
  - **Shared SR-MPLS P2MP**: MPLS Label carries an upstream-assigned label
    (RFC 5331) or global Domain-wide Common Block (DCB, RFC 9573) label,
    imposed before the `Tree-SID` label.
  - **Shared MVPN SRv6 P2MP & All EVPN SRv6 P2MP**: Ingress PE attaches BGP
    Prefix-SID attribute (RFC 8669) with SRv6 L3 Service TLV (`End.DTMC4`/
    `6`/`46`) or SRv6 L2 Service TLV (`End.DT2M`). The service SID is placed
    last in the SRH; optional RFC 9252 Transposition Scheme places up to 20
    Function bits in the PTA MPLS Label field (`Transposition Length <= 20`
    and `<= Function Length`; otherwise MPLS Label and Transposition Length/
    Offset MUST be `0`). Egress PE uses `"look at next SID in SRH"` (RFC 9524)
    and MUST NOT install the upstream-assigned service SID in its FIB.

## 4. EVPN Split-Horizon Filtering for ES Multihoming (Section 4.1.2)

- **SR-MPLS**: Follows RFC 7432 Section 8.3.1.2. For shared P2MP P-tunnels,
  label stack order top-to-bottom is: `Tree-SID` -> `EVI context label` ->
  `ESI label` (BoS).
- **SRv6**: Uses upstream-assigned `Arg.FE2` argument of `End.DT2M` (signaled
  via ESI Label Extended Community + BGP Prefix-SID on Ethernet A-D per ES
  route per RFC 9252/9819), merged by bitwise logical OR into the SRv6 SID
  in the SRH by the ingress PE.

## 5. Ingress Replication with SLA over SR (Sections 3.3, 4.2)

- Extends BGP Updates for AFI/SAFI `1/129` (MVPN-IPv4), `2/129` (MVPN-IPv6),
  and `25/70` (L2VPN-EVPN) to carry the Color Extended Community (RFC 9012)
  and Color-Only Type (RFC 9830 Section 3) on Leaf / Intra-AS I-PMSI / IMET
  A-D routes.
- Ingress PE steers replicated unicast copies into the matching SR-TE Policy
  `(Color, Egress PE)` per RFC 9256:
  - **SR-MPLS**: Imposes `<SR-TE segment list, IR/BUM BoS label>` (plus ESI
    label at BoS if split-horizon is active).
  - **SRv6**: Uses outer IPv6 + SRH with SR-TE segment list terminating at
    the egress PE's routable `End.DTMC*` or `End.DT2M` (+ optional `Arg.FE2`)
    SID.
- Color Extended Community is **not** used with SR P2MP P-tunnels (where the
  ingress PE defines tree-wide TE constraints/objectives in the SR P2MP
  Policy Candidate Path).

## 6. IANA Registrations (Section 5)

| Registry                | Value           | Meaning / Behavior | Reference |
| ----------------------- | --------------- | ------------------ | --------- |
| PMSI Tunnel Types       | `0x0C`          | SR-MPLS P2MP Tree  | RFC 10018 |
| PMSI Tunnel Types       | `0x0D`          | SRv6 P2MP Tree     | RFC 10018 |
| SRv6 Endpoint Behaviors | `76` (`0x004C`) | `End.DTMC4`        | RFC 10018 |
| SRv6 Endpoint Behaviors | `77` (`0x004D`) | `End.DTMC6`        | RFC 10018 |
| SRv6 Endpoint Behaviors | `78` (`0x004E`) | `End.DTMC46`       | RFC 10018 |
