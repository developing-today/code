# RFC 9960: Segment Routing Point-to-Multipoint Policy

- **Document:** [RFC 9960](https://www.rfc-editor.org/info/rfc9960/)
- **Status:** Proposed Standard (IETF Standards Track)
- **Area / Working Group:** Routing Area (RTG) / Protocols for IP Multicast (PIM)
- **Published:** April 2026
- **Updates:** RFC 9524
- **Authors:** R. Parekh (Ed., Arrcus), D. Voyer (Ed., Cisco), C. Filsfils (Cisco), H. Bidgoli (Nokia), Z. Zhang (Juniper)
- **DOI:** `10.17487/RFC9960`

## 1. Purpose and Scope

RFC 9960 defines the Segment Routing Point-to-Multipoint (SR P2MP) Policy architecture for instantiating loop-free multicast distribution trees over SR-MPLS (RFC 8660) and SRv6 (RFC 8986) networks. An SR P2MP Policy stitches together Replication segments (RFC 9524) across a Root node, intermediate Replication nodes, Bud nodes (acting as both Leaf and Replication nodes), and Leaf nodes, programmed by a centralized controller (such as a PCE) without requiring per-tree hop-by-hop multicast signaling in the underlay.

## 2. Core Data Model and Identifiers

### 2.1 SR P2MP Policy Tuple

An SR P2MP Policy is uniquely identified within an SR domain by the tuple `<Root, Tree-ID>`:

| Field     | Type / Width            | Semantics                                |
| --------- | ----------------------- | ---------------------------------------- |
| `Root`    | IPv4 or IPv6 address    | Node address of the P2MP tree root       |
| `Tree-ID` | 32-bit unsigned integer | Root-unique identifier for the P2MP tree |

### 2.2 Candidate Paths (CPs)

An SR P2MP Policy contains one or more Candidate Paths (CPs), following RFC 9256 selection and tiebreaking rules. Each CP is identified by `<Protocol-Origin, Originator, Discriminator>`. Only one CP is active at any time; a disjoint backup CP MAY be pre-instantiated for path protection.

### 2.3 P2MP Tree Instances (PTIs) and Normative Update to RFC 9524

Each Candidate Path comprises zero or more P2MP Tree Instances (PTIs), each identified by a 16-bit unsigned `Instance-ID`:

- **Single active PTI invariant:** One and only one PTI MUST be active for a given CP. Multiple PTIs MAY coexist transiently during Make-Before-Break (MBB) re-optimization.
- **Normative update to RFC 9524:** RFC 9960 updates the Replication-ID of RFC 9524 to `<Root, Tree-ID, Instance-ID>`, making the full control-plane Replication segment identifier `<Root, Tree-ID, Instance-ID, Node-ID>`.
- **Backward mapping:** The simple 32-bit Replication-ID use case of RFC 9524 maps to `<0.0.0.0, Tree-ID, 0, Node-ID>` (IPv4) or `<::, Tree-ID, 0, Node-ID>` (IPv6).

## 3. Steering, SIDs, and Data-Plane Behavior

- **Tree-SID:** The Replication-SID allocated at the Root node for an SR P2MP Policy. Reuse of the same Tree-SID value across intermediate Replication nodes and Leaf nodes is RECOMMENDED for operational simplicity. In SRv6, the shared value corresponds to the `FUNCT` portion while the `LOC` (locator) prefix varies per node.
- **Binding SID (BSID):** A BSID associated with the SR P2MP Policy SHOULD remain constant across Candidate Path and PTI transitions so upstream steering state is undisturbed during MBB or failover.
- **Steering modes:** Traffic enters an SR P2MP Policy at the Root via either local-policy-based steering (color/route mapping) or Tree-SID-based forwarding.
- **SR-MPLS label allocation:** Replication-SIDs and BSIDs in SR-MPLS SHOULD be allocated from the Segment Routing Local Block (SRLB), NOT from the Segment Routing Global Block (SRGB).

## 4. Leaf Nodes and Shared Replication Segments

### 4.1 Leaf Replication Segments

- **SR-MPLS:** Leaf Replication segments MAY be omitted when service-context labels are globally unique across the domain (for example, upstream-assigned labels or Domain-wide Common Block labels per RFC 9573).
- **SRv6:** Leaf Replication segments MUST be instantiated because SRv6 does not use Penultimate Hop Popping (PHP); the service-context SRv6 SID appears as the final SID in the Segment Routing Header (SRH, RFC 8754).

### 4.2 Shared Replication Segments

Shared Replication segments (such as those used for local protection of shared downstream subtrees) MUST set `Root = 0` (`0.0.0.0` or `::`), `Instance-ID = 0`, and a node-unique `Tree-ID`.

## 5. Controller Operations, Protection, and Security

### 5.1 Controller Lifecycle

A centralized controller (programmed via PCEP, BGP, or NETCONF/YANG) performs topology and capability discovery, computes loop-free PTIs, orchestrates Make-Before-Break transitions, instantiates Leaf and intermediate Replication nodes before activating the Root, tears down a PTI upon Root failure, and rate-limits operational syslog alerts.

### 5.2 Protection Mechanisms

- **Local protection:** Backup SR Policies, LFA, or TI-LFA (RFC 9855) protect links and nodes between Replication segments.
- **Path protection:** A disjoint backup Candidate Path provides end-to-end resilience.

### 5.3 Security Considerations

- **SR-MPLS:** Relies on per-interface MPLS boundary protection to prevent external label injection.
- **SRv6:** Requires inbound infrastructure access control lists (IACLs) and source address validation (BCP 38) at domain edges; operators must account for potential ICMPv6 Parameter Problem Code 2 DoS vectors on malformed SRHs.

## 6. IANA Considerations

RFC 9960 requires no IANA actions (Section 6).

## 7. Implementation Checklist

1. Represent SR P2MP Policies by `<Root, Tree-ID>`, CPs by `<Protocol-Origin, Originator, Discriminator>`, and PTIs by 16-bit `Instance-ID`.
2. Enforce the RFC 9524 update: encode control-plane Replication segments as `<Root, Tree-ID, Instance-ID, Node-ID>`, defaulting unused Root/Instance-ID fields to zero.
3. Enforce exactly one active PTI per CP while supporting transient dual-PTI state for MBB.
4. Allocate SR-MPLS Replication-SIDs and BSIDs from SRLB; keep BSID stable across CP/PTI changes.
5. Always instantiate Leaf Replication segments for SRv6; allow omission for SR-MPLS only with globally unique service labels.
6. Sequence controller provisioning Leaves/intermediate nodes first, Root last.
