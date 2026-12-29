# RFC 9572: Updates to EVPN Broadcast, Unknown Unicast, or Multicast (BUM) Procedures

## Metadata

- **RFC**: 9572
- **Title**: Updates to EVPN Broadcast, Unknown Unicast, or Multicast (BUM) Procedures
- **Published**: May 2024
- **Status**: Proposed Standard (IETF BESS Working Group, Routing Area)
- **Authors**: Z. Zhang, W. Lin, J. Rabadan, K. Patel, A. Sajassi
- **Updates**: RFC 7432
- **DOI**: `10.17487/RFC9572`
- **Source**: https://www.rfc-editor.org/info/rfc9572/

## 1. Scope and Motivation (Sections 1, 2)

RFC 7432 deferred detailed EVPN Broadcast, Unknown Unicast, and Multicast (BUM) procedures to VPLS multicast (RFC 7117), leaving gaps for selective multicast tunnels (S-PMSI) and provider tunnel segmentation across Autonomous Systems (ASes) and administrative regions. RFC 9572 updates RFC 7432 to specify EVPN-specific selective multicast and inter-AS / inter-region tunnel segmentation procedures without modifying RFC 7117 or RFC 7524.

## 2. New EVPN NLRI Route Types (Section 3)

RFC 9572 defines three new EVPN route types (extending types 1-8 from RFC 7432, RFC 9136, and RFC 9251):

| Route Type | Name                        | Key NLRI Fields                                                                                                                          |
| :--------- | :-------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------- |
| `9`        | Per-Region I-PMSI A-D route | `RD` (8B, Type 1), `Ethernet Tag ID` (4B), `Region ID` (8B, EC-encoded)                                                                  |
| `10`       | S-PMSI A-D route            | `RD` (8B, Type 1), `Ethernet Tag ID` (4B), `Multicast Source` (len+val), `Multicast Group` (len+val), `Originator's Addr` (len + 4B/16B) |
| `11`       | Leaf A-D route              | `Route Key` (embedded triggering PMSI NLRI), `Originator's Addr` (len + 4B/16B)                                                          |

For Type 9 and Type 10 NLRIs, the Type 1 RD Administrator sub-field MUST match that of all non-Leaf A-D EVPN routes originated by the same router for the EVI.

## 3. Selective Multicast and Segmentation Procedures (Sections 4-7)

- **Selective Multicast (Section 4)**: Complements RFC 9251 SMET routes by enabling RFC 7117-style S-PMSI/Leaf A-D signaling (including wildcard and RFC 8534 optimizations) per Ethernet Tag for high-rate flows or non-IR/non-BIER tunnel types. An egress NVE MAY omit a requested Leaf A-D route if it already advertised a matching SMET route, and the source NVE MUST accept the SMET route in its place.
- **Inter-AS Segmentation (Section 5)**:
  - Follows the MVPN model rather than VPLS single-ASBR propagation: each ASBR re-advertises its best Inter-AS A-D route into IBGP and roots its own intra-AS segment.
  - The PTA MUST specify the segment tunnel; if leaf discovery is needed, the ASBR MUST set the PTA `L` flag to `1` and auto-configure an import Route Target (RT) to accept Leaf A-D routes.
  - **I-PMSI Leaf Tracking (Section 5.2)**: Ingress PEs keep `L = 0` in IMET A-D routes and MUST determine leaves from BGP **Next Hop** (not Originating Router's IP). When re-advertising IMET routes for Ingress Replication, an ASBR MUST assign the same label for the same Ethernet Tag ID and EVI, and ingress PEs MUST deduplicate identical `(nexthop, label)` branches.
  - **Backward Compatibility & Designated ASBR (Section 5.3)**: Upgraded PEs set bit `8` (`Segmentation Support`) in the Multicast Flags Extended Community. Per-PE I-PMSI routes stay local to the AS while ASBRs advertise Per-Region I-PMSI A-D routes (Type 9) externally. If legacy PEs exist in a downstream AS, ASBRs attach a DF Election EC (RFC 8584, `AC-DF` bit cleared) to elect one Designated ASBR to forward to legacy PEs.
- **Inter-Region Segmentation (Section 6)**: Generalizes RFC 7524 inter-area segmentation to BGP-defined regions with Regional Border Routers (RBRs). Unlike RFC 7524, EVPN RBRs **change the BGP Next Hop** when re-advertising I/S-PMSI A-D routes and **do not use S-NH-EC**; Leaf A-D routes target the upstream RBR via an IP-based RT built from that Next Hop (compatible with RFC 4684 constrained route distribution).
- **Multihoming (Section 7)**: Ethernet Segment Identifier (ESI) labels SHOULD be allocated from a Domain-wide Common Block (DCB, RFC 9573) across all tunnel types, including Ingress Replication (RFC 7988).

## 4. IANA and Security Considerations (Sections 8, 9)

- **IANA Allocations (Section 8)**:
  - "EVPN Route Types": `9` (Per-Region I-PMSI A-D route), `10` (S-PMSI A-D route), `11` (Leaf A-D route).
  - "Multicast Flags Extended Community" (RFC 9251): Bit `8` (`Segmentation Support`, Change Controller: IETF).
- **Security Considerations (Section 9)**: Introduces no new security risks beyond RFC 6513, RFC 6514, RFC 7117, RFC 7432, and RFC 7524.
