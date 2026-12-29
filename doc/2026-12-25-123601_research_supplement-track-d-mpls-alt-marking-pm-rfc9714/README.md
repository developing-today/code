# MPLS Alternate-Marking Performance Measurement Encapsulation Supplement (RFC 9714)

- **Batch**: 21513-b679 (Track D: D898-D900)
- **Program Refs**: Refs #21513, Refs #18437, Refs #20785
- **Primary Standard**: RFC 9714, _Encapsulation for MPLS Performance Measurement with the Alternate-Marking Method_ (February 2025, Proposed Standard, MPLS WG / RTG Area)
- **Authors**: W. Cheng (Ed.), X. Min (Ed.), T. Zhou, J. Dai, Y. Peleg
- **Source URL**: https://www.rfc-editor.org/info/rfc9714/
- **DOI**: https://doi.org/10.17487/RFC9714

## 1. Scope and Lifecycle Context (D898)

RFC 9714 specifies an MPLS data-plane encapsulation enabling the Alternate-Marking Method (RFC 9341) for passive, flow-based packet loss, delay, and jitter measurement across MPLS networks. The MPLS Working Group explicitly noted that this encapsulation is an interim specification intended to transition to Historic status once MPLS Network Actions (MNA, RFC 9613) encapsulation is published.

## 2. Three-Label Encapsulation and Bit Semantics (D899)

RFC 9714 inserts a 3-label sequence into the MPLS label stack:

1. **Extension Label (`XL = 15`)**: Copies Traffic Class (TC) and TTL from the immediately preceding label and MUST have Bottom of Stack `BoS = 0` (packets with `BoS = 1` on `XL` are discarded).
2. **Flow-ID Label Indicator (`FLI = 18`)**: A newly assigned IANA Extended Special-Purpose Label that forms a Composite Special Purpose Label (`cSPL`, RFC 9017) with `XL`. Copies TC and TTL from the preceding label and MUST have `BoS = 0` (packets with `BoS = 1` on `FLI` are discarded).
3. **Flow-ID Label (`FL`)**: Carries a 20-bit Flow-ID unique within the administrative domain (never in the reserved 0-15 range), MUST have `TTL = 0`, and cannot appear at the top of the label stack.

The 3-bit TC field of the `FL` label is repurposed for alternate-marking flags:

| Bit   | Name        | Semantics                                               |
| ----- | ----------- | ------------------------------------------------------- |
| Bit 0 | `L` (Loss)  | Alternating loss-measurement color (`0` or `1`)         |
| Bit 1 | `D` (Delay) | Alternating delay-measurement color (`0` or `1`)        |
| Bit 2 | `T` (Type)  | Measurement scope: `1` = edge-to-edge, `0` = hop-by-hop |

## 3. Placement, Capabilities, and Security Controls (D900)

- **Layering and PHP**: Marking may be applied at the transport layer, the service/VC layer, or both simultaneously (using distinct, independent `FL` values). Penultimate Hop Popping (PHP) should be disabled unless the penultimate LSR pops the entire `XL + FLI + FL` triplet and excluding egress measurement is acceptable.
- **Flow-ID Allocation**: Flow-IDs are allocated by an NMS or SDN controller via manual operator trigger or automatic IPFIX (RFC 7011) export from ingress LSRs.
- **Capability Discovery and Deep Stacks**: RFC 9714 defines **Flow-ID Label Capability (FLC)** and **Flow-ID Readable Label Depth (FRLD)** (analogous to ELC/ERLD). In deep Segment Routing label stacks exceeding FRLD, identical `FL` sequences MAY be interleaved between SIDs so intermediate nodes can read them.
- **ECMP Mitigation**: To avoid path shifts caused by adding extra labels to the hash input, operators should pair marking with Entropy Labels (RFC 6790) or mark all flows uniformly.
- **Controlled-Domain Security**: Per RFC 9341 Section 7.1, RFC 9714 MUST only operate inside controlled administrative domains. Boundary nodes MUST enforce ACLs to filter outbound `FLI` packets and drop inbound `FLI` packets arriving from external domains.
