# Research Supplement: IETF RFC 9545 - Path Segment Identifier in MPLS-Based Segment Routing Networks

- **Batch / Track**: `21513-b653` / Track G (`G862-G864`)
- **Primary Source**: IETF RFC 9545, *Path Segment Identifier in MPLS-Based Segment Routing Networks* (Proposed Standard, SPRING Working Group, Routing Area, W. Cheng, H. Li, C. Li, R. Gandhi, R. Zigler, February 2024, DOI `10.17487/RFC9545`)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9545/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

In MPLS-based Segment Routing (SR-MPLS), packets carry an ordered list of Segment Identifiers (SIDs) encoded as an MPLS label stack. Because intermediate transit nodes pop top labels as packets traverse the network, the egress node cannot determine which specific SR path a received packet traversed from the remaining label stack alone. RFC 9545 defines a **Path Segment Identifier (PSID)** to uniquely identify an SR path on the egress node, enabling end-to-end Operations, Administration, and Maintenance (OAM), passive and active performance measurement (PM), and bidirectional SR path correlation.

## 2. Normative Specification Summary

### 2.1 Allocation and Label Placement

- A Path Segment is a single local MPLS label allocated from the egress node's **Segment Routing Local Block (SRLB)** as defined in RFC 8402.
- The PSID MUST uniquely identify an SR path on the egress node (or a group of SR paths when explicitly configured for shared correlation).
- The PSID is inserted into the MPLS label stack by the ingress node and MUST NOT be popped by intermediate transit nodes prior to reaching the egress node.
- When the PSID is the bottom label in the stack, its Bottom-of-Stack (`S`) bit MUST be set to `1`; otherwise, its `S` bit MUST be `0`.
- The Time-to-Live (TTL) field in the PSID MPLS label stack entry MAY be set to any non-zero value (it MUST NOT be `0`).

### 2.2 Egress Processing and OAM Interaction

- Upon receiving a packet carrying a PSID, the egress node MUST pop the PSID label and MAY use the PSID value to identify the SR path for further processing (such as performance measurement counters, telemetry export, or reverse-path lookup).
- For active OAM over SR-MPLS paths, the Generic Associated Channel Label (GAL) and Generic Associated Channel Header (G-ACh) per RFC 5586 MAY follow the bottom of the label stack alongside the PSID.
- Ingress label imposition capacity MUST account for the PSID: the **Maximum SID Depth (MSD)** advertised via IGP (RFC 8491) or PCEP (RFC 8664) represents the total number of MPLS labels the ingress can impose, including the PSID.

## 3. Architectural Relevance to `developing-today/code`

1. **Deterministic Path Telemetry Without Per-Flow Transit State**: Adding a single egress-scoped SRLB label preserves SR-MPLS's stateless core while giving the egress node an unambiguous path handle for packet-loss and delay accounting.
2. **Label Stack Budgeting**: Control-plane path computation engines that synthesize SR-MPLS stacks must reserve one label slot within the headend's advertised MSD whenever path-level PM or bidirectional correlation is requested.
3. **Composable OAM Framing**: Keeping PSID processing orthogonal to GAL/ACH encapsulation allows existing RFC 5586 OAM probes to fate-share with production SR traffic without modifying transit forwarding tables.

## 4. Verification Checklist for Downstream Implementers

- Confirm PSID values are allocated exclusively from the egress node's SRLB range and never collide with SRGB or dynamic LSP labels.
- Verify headend path computation deducts 1 label from available Base MPLS Imposition MSD when PSID insertion is enabled.
- Verify egress forwarding planes pop the PSID unconditionally and reject or handle TTL=0 according to MPLS exception rules.
- Confirm bidirectional path bindings pair forward and reverse PSIDs cleanly in control-plane state without leaking state to transit LSRs.
