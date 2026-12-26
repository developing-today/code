# RFC 9857: Advertisement of Segment Routing Policies Using BGP - Link State

- **RFC**: [RFC 9857](https://www.rfc-editor.org/info/rfc9857/)
- **Status**: Proposed Standard
- **Published**: October 2025
- **Working Group / Area**: IDR (Inter-Domain Routing) / RTG
- **Authors**: S. Previdi, K. Talaulikar (Ed.), J. Dong, H. Gredler, J. Tantsura
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track F, F940-F942)

## 1. Scope and Architecture

RFC 9857 extends BGP - Link State (BGP-LS, RFC 9552) to report Segment Routing
(SR) Policy operational state at the individual candidate path level for both
SR-MPLS and SRv6 (RFC 8402, RFC 9256), covering explicit and dynamic candidate
paths (composite candidate paths are out of scope).

- **BGP-LS Producers**: Either the SR Policy headend node directly or a PCE
  reporting on behalf of PCC headends.
- **Complement to BGP SR Policy SAFI**: Complements RFC 9830 / RFC 9831 by
  reporting operational headend state back to controllers, parent PCEs, and
  NMS visualization systems.

## 2. SR Policy Candidate Path NLRI and Core Code Points (Sections 2-4, 8)

- **BGP-LS NLRI Type**: `5` (`SR Policy Candidate Path NLRI`)
- **BGP-LS Protocol-ID**: `9` (`Segment Routing`) -- MUST be used for SR Policy
  advertisements.
- **Local Node Descriptors (TLV 256)**: Identifies the SR Policy headend node
  ONLY (a PCE MUST NOT put its own identifiers in Local Node Descriptors). MUST
  include IPv4 Router-ID (TLV 1028) and/or IPv6 Router-ID (TLV 1029). When the
  headend is the producer, MUST also include BGP Router-ID (TLV 516) and AS
  Number (TLV 512).
- **SR Policy Candidate Path Descriptor (TLV 554)**: Mandatory NLRI TLV
  (length 24, 36, or 48 octets) carrying `Protocol-Origin`, Flags (`E`=IPv6
  Endpoint, `O`=IPv6 Originator), `Endpoint` (4/16B), `Policy Color` (4B),
  `Originator ASN` (4B), `Originator Address` (4/16B), and `Discriminator` (4B).

### 2.1 SR Policy Protocol-Origin Registry (Section 8.4)

| Code Point | Protocol-Origin                             |
| ---------- | ------------------------------------------- |
| `0`        | Reserved                                    |
| `1`        | PCEP                                        |
| `2`        | BGP SR Policy                               |
| `3`        | Configuration (CLI, YANG/NETCONF)           |
| `10`       | PCEP (when BGP-LS Producer is PCE)          |
| `20`       | BGP SR Policy (when BGP-LS Producer is PCE) |
| `30`       | Configuration (when BGP-LS Producer is PCE) |
| `251-255`  | Reserved for Private Use                    |

## 3. BGP-LS Attribute TLVs for SR Policy State (Sections 5 and 8.3)

| TLV Code | Name                              | Key Fields / Semantics                                                                                                      |
| -------- | --------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `1201`   | SR Binding SID                    | Length 12 or 36B; Flags `D,B,U,L,F`; BSID + Specified BSID (SRv6 use deprecated in favor of TLV 1212)                       |
| `1212`   | SRv6 Binding SID                  | Flags `B,U,F`; 16B BSID + 16B Specified BSID; optional sub-TLVs 1250 (Endpoint Behavior) and 1252 (SID Structure, RFC 9514) |
| `1202`   | SR Candidate Path State           | 8B: `Priority` (1B), Flags `S,A,B,E,V,O,D,C,I,T,U` (2B), `Preference` (4B)                                                  |
| `1213`   | SR Policy Name                    | Variable symbolic name (no NUL terminator; <=255B recommended)                                                              |
| `1203`   | SR Candidate Path Name            | Variable symbolic name (no NUL terminator; <=255B recommended)                                                              |
| `1204`   | SR Candidate Path Constraints     | Flags `D,P,U,A,T,S,F,H` (`P` and `U` mutually exclusive), `MTID`, `Algorithm`, constraint sub-TLVs                          |
| `1208`   | SR Affinity Constraint            | Sub-TLV of 1204; Exclude-Any, Include-Any, Include-All EAG bitmasks (RFC 7308)                                              |
| `1209`   | SR SRLG Constraint                | Sub-TLV of 1204; excluded 4B SRLG values                                                                                    |
| `1210`   | SR Bandwidth Constraint           | Sub-TLV of 1204; 4B IEEE 754 float bytes/sec                                                                                |
| `1211`   | SR Disjoint Group Constraint      | Sub-TLV of 1204; Request Flags `S,N,L,F,I`, Status Flags `S,N,L,F,I,X`, 4B Group ID or PCEP ASSOCIATION object (RFC 8697)   |
| `1214`   | SR Bidirectional Group Constraint | Sub-TLV of 1204; Flags `R` (Reverse), `C` (Co-routed), Group ID or PCEP ASSOCIATION                                         |
| `1215`   | SR Metric Constraint              | Sub-TLV of 1204; 12B: `Metric Type`, Flags `O,M,A,B`, `Metric Margin` (4B), `Metric Bound` (4B)                             |
| `1205`   | SR Segment List                   | Flags `D,E,C,V,R,F,A,T,M`, `MTID`, `Algorithm`, `Weight` (4B), ordered segment sub-TLVs                                     |
| `1206`   | SR Segment                        | Sub-TLV of 1205; `Segment Type` (1-11 mapping Types A-K), Flags `S,E,V,R,A`, 4B/16B SID, descriptor                         |
| `1207`   | SR Segment List Metric            | Sub-TLV of 1205; 16B: `Metric Type`, Flags `M,A,B,V`, Margin, Bound, Computed `Metric Value`                                |
| `1216`   | SR Segment List Bandwidth         | Sub-TLV of 1205; 4B IEEE 754 allocated bytes/sec                                                                            |
| `1217`   | SR Segment List Identifier        | Sub-TLV of 1205; 4B non-zero unsigned ID scoped to candidate path                                                           |

## 4. Segment Descriptor Types and Metric Types (Sections 8.5-8.6)

- **BGP-LS SR Segment Descriptor Types**: `1-11` map 1-to-1 to RFC 9256 Segment
  Types `A` through `K` (`1`=SR-MPLS label, `2`=SRv6 SID, `3-8`=SR-MPLS
  prefix/adjacency descriptors, `9-11`=SRv6 End/End.X descriptors); `0`
  Reserved, `12-255` Unassigned.
- **BGP-LS SR Policy Metric Types**: `0`=IGP, `1`=Min Unidirectional Delay,
  `2`=TE, `3`=Hop Count, `4`=SID List Length, `5`=Bandwidth (RFC 9843),
  `6`=Avg Unidirectional Delay, `7`=Unidirectional Delay Variation, `8`=Loss,
  `9-127`=Unassigned, `128-255`=User Defined.

## 5. Security Considerations (Section 9)

- SR Policy state carries sensitive network topology, endpoint, and SID data
  and MUST remain strictly confined within the trusted SR domain.
- Operators MUST isolate BGP-LS sessions from external BGP (EBGP) peerings
  outside the SR domain to prevent accidental leakage (RFC 9552).
