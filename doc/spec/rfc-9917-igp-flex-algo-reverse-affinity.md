# RFC 9917: IGP Flexible Algorithms Reverse Affinity Constraint

- **RFC:** [RFC 9917](https://www.rfc-editor.org/info/rfc9917/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Published:** January 2026
- **Authors:** P. Psenak, J. Horn, A. Dhamija
- **Working Group / Area:** Link State Routing (LSR) / Routing Area (RTG)
- **Updates:** RFC 9350, RFC 9843
- **DOI:** `10.17487/RFC9917`
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785` (Batch `21513-b726`, Track W `W961-W963`)

## 1. Scope and Operational Motivation

IGP Flexible Algorithm (Flex-Algorithm, RFC 9350) computes constraint-based
paths inside IS-IS and OSPF (OSPFv2 and OSPFv3) domains. Prior rules prune links
using forward-direction Administrative Groups (AGs / link colors), Shared Risk
Link Groups (SRLGs), minimum bandwidth (FAEMB, RFC 9843), and maximum delay
(FAEMD, RFC 9843).

RFC 9917 extends Flex-Algorithm so path computation can evaluate Extended
Administrative Groups (RFC 7308) advertised on the **reverse direction** of a
point-to-point link. For a directed edge A -> B, faults such as Cyclic
Redundancy Check (CRC) or other input errors are often detectable only at the
receiving node B. Node B can tag the reverse edge B -> A with an Extended
Administrative Group when error thresholds are exceeded, and Flex-Algorithm
computation evaluating A -> B can prune the forward link based on that reverse
affinity.

RFC 9917 also updates RFC 9350 and RFC 9843 by establishing the IANA
"IGP Flex-Algorithm Path Computation Rules" registry to maintain an ordered,
extensible sequence of pruning rules.

## 2. Deployment Considerations (Section 4)

- Threshold-based setting of link Extended Administrative Groups must avoid
  excessive flooding and continuous Flex-Algorithm SPF recalculation.
- Operators should use hysteresis (two distinct thresholds: a higher threshold
  to set the Extended Administrative Group and a lower threshold to unset it).
- Existing IS-IS LSP and OSPF LSA origination throttling mechanisms should be
  used to dampen rapid affinity transitions.

## 3. Protocol Encodings (Sections 5-10)

### 3.1 IS-IS FAD Sub-Sub-TLVs (Sections 5-7)

Carried inside the IS-IS Flexible Algorithm Definition (FAD) Sub-TLV. Wire
format: 1-octet `Type`, 1-octet `Length` (variable, **MUST** be a multiple of 4
octets; otherwise the receiver **MUST** ignore the entire sub-TLV), followed by
`Extended Admin Group` (RFC 7308).

| Type | Name                                                    | Multi-Occurrence Rules                                                                                                                                                                                                        |
| ---- | ------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 10   | Flexible Algorithm Exclude Reverse Admin Group (FAERAG) | MUST NOT appear more than once in a single FAD Sub-TLV (if duplicated, ignore the FAD Sub-TLV). Across a set of FAD Sub-TLVs for a Flex-Algorithm from one IS, use first occurrence in lowest-numbered LSP and ignore others. |
| 11   | Flexible Algorithm Include-Any Reverse Admin Group      | Same format and single-occurrence / lowest-numbered-LSP rules as Type 10.                                                                                                                                                     |
| 12   | Flexible Algorithm Include-All Reverse Admin Group      | Same format and single-occurrence / lowest-numbered-LSP rules as Type 10.                                                                                                                                                     |

### 3.2 OSPF FAD Sub-TLVs (Sections 8-10)

Carried inside the OSPF FAD TLV (for both OSPFv2 and OSPFv3). Wire format:
2-octet `Type`, 2-octet `Length` (variable, **MUST** be a multiple of 4 octets;
otherwise ignore the entire sub-TLV), followed by `Extended Admin Group`
(RFC 7308).

| Type | Name                                                         | Multi-Occurrence Rule                                                                       |
| ---- | ------------------------------------------------------------ | ------------------------------------------------------------------------------------------- |
| 10   | OSPF Flexible Algorithm Exclude Reverse Admin Group (FAERAG) | MUST NOT appear more than once in an OSPF FAD TLV (if duplicated, ignore the OSPF FAD TLV). |
| 11   | OSPF Flexible Algorithm Include-Any Reverse Admin Group      | Same format and single-occurrence rule as Type 10.                                          |
| 12   | OSPF Flexible Algorithm Include-All Reverse Admin Group      | Same format and single-occurrence rule as Type 10.                                          |

## 4. Path Computation Pruning Rules (Sections 11 and 12.3)

RFC 9917 augments Section 13 of RFC 9350 with three reverse-direction rules
(Rules 8, 9, and 10) registered in the new IANA "IGP Flex-Algorithm Path
Computation Rules" registry (registration policy: Expert Review per RFC 8126,
no upper bound on rule count):

| Seq | Rule Summary                                                                        | Reference       |
| --- | ----------------------------------------------------------------------------------- | --------------- |
| 1   | Prune link if any Exclude Admin Group color is set on forward link                  | RFC 9350 Sec 13 |
| 2   | Prune link if link belongs to any Exclude SRLG                                      | RFC 9350 Sec 13 |
| 3   | Prune link if none of the Include-Any Admin Group colors are set on forward link    | RFC 9350 Sec 13 |
| 4   | Prune link if not all Include-All Admin Group colors are set on forward link        | RFC 9350 Sec 13 |
| 5   | Prune link if non-IGP FAD metric is not advertised (MUST NOT assume 0)              | RFC 9350 Sec 13 |
| 6   | Prune link if advertised Maximum Link Bandwidth fails FAEMB rule                    | RFC 9843 Sec 6  |
| 7   | Prune link if advertised Min Unidirectional Link Delay fails FAEMD rule             | RFC 9843 Sec 6  |
| 8   | Prune link if any Exclude Reverse Admin Group is set on reverse direction           | RFC 9917 Sec 11 |
| 9   | Prune link if no Include-Any Reverse Admin Group is set on reverse direction        | RFC 9917 Sec 11 |
| 10  | Prune link if not all Include-All Reverse Admin Groups are set on reverse direction | RFC 9917 Sec 11 |

### 4.1 Designated Expert Registry Guidance (Section 12.3.1)

- New constraint rules **MAY** be inserted at any position (nodes not supporting
  a constraint do not participate in a Flex-Algorithm whose FAD includes it).
- Relative ordering of existing rules **MUST NOT** be altered.
- Existing rules **MUST NOT** be deleted, merged, or repeated.

## 5. Security Considerations (Section 13)

Inherits all security considerations from RFC 9350 (IGP Flexible Algorithm).

## 6. Normative References

- [RFC 2119](https://www.rfc-editor.org/info/rfc2119/) / [RFC 8174](https://www.rfc-editor.org/info/rfc8174/) (BCP 14)
- [RFC 7308](https://www.rfc-editor.org/info/rfc7308/) (Extended Administrative Groups in MPLS-TE)
- [RFC 9350](https://www.rfc-editor.org/info/rfc9350/) (IGP Flexible Algorithm)
- [RFC 9843](https://www.rfc-editor.org/info/rfc9843/) (IGP Flexible Algorithms: Bandwidth, Delay, Metrics, and Constraints)
