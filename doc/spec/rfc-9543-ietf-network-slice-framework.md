# RFC 9543: A Framework for Network Slices in Networks Built from IETF Technologies

- **Status:** Informational (March 2024)
- **Working Group / Area:** TEAS / Routing Area (RTG)
- **Authors:** A. Farrel (Ed.), J. Drake (Ed.), R. Rokui, S. Homma, K. Makhijani, L. Contreras, J. Tantsura
- **DOI:** `10.17487/RFC9543`
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9543/
- **Related Standards:** RFC 8309 (Service Models), RFC 8453 (ACTN), RFC 9408 (SAP YANG), RFC 9544 (Precision Availability Metrics), 3GPP TS 23.501 / TS 28.530

## 1. Overview & Terminology Scope

RFC 9543 establishes the architecture, terminology, and management framework for **RFC 9543 Network Slices** (termed "IETF Network Slices" within the document itself) -- logical partitions of a shared IETF-technology underlay network (IP, MPLS, optical) that deliver connectivity coupled with explicit performance and resource commitments between endpoints.

Use cases include 5G transport slicing (eMBB, URLLC, mMTC between RAN and CN), wholesale network services, multi-operator infrastructure sharing, NFV connectivity, and Data Center Interconnect.

### 1.1 Service vs. Realization

- **RFC 9543 Network Slice Service:** The customer-facing service expressed abstractly in terms of endpoints (**SDPs**), **connectivity constructs**, and **SLOs/SLEs** -- strictly agnostic to underlay technologies.
- **RFC 9543 Network Slice:** The provider-side realization of that service by partitioning underlay resources (via **Network Resource Partitions (NRPs)** and optional **Filtered Topologies**) and applying traffic engineering, scheduling, and isolation mechanisms.

## 2. Core Architectural Concepts

### 2.1 Service Demarcation Points (SDPs) & Ancillary CEs

- **SDP:** Abstract ingress/egress endpoint of a slice service (uniquely identified per customer slice; may be abstracted as a SAP per RFC 9408). Depending on provider/customer agreement, an SDP can sit inside a managed CE, at the CE-facing side of the Attachment Circuit (AC), on the customer-facing PE port, or inside the PE (flow-classified).
- **Ancillary CE:** A non-customer endpoint (e.g., provider-hosted DNS, IPTV server, hub, or Service Function Chain node) participating in a connectivity construct, either with an explicit address or as a placeholder resolved at instantiation time.

### 2.2 Connectivity Constructs (Section 4.2.1)

| Construct | Endpoints                          | SLO/SLE Scope & Notes                                                                                                          |
| --------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| **P2P**   | 1 sending SDP -> 1 receiving SDP   | Private wire / tunnel semantics; bidirectional unicast uses two P2P constructs (optionally paired with a fate-sharing SLE).    |
| **P2MP**  | 1 sending SDP -> N receiving SDPs  | Multicast/broadcast distribution; one SLO/SLE set at the sender applies to all receivers.                                      |
| **A2A**   | Any SDP -> any SDP(s) in construct | Implies provider-side routing (e.g., L3VPN or hub-and-spoke); SLOs/SLEs apply per sending SDP without sender-receiver linkage. |

Multipoint-to-Point (MP2P) is modeled via multiple P2P constructs; Multipoint-to-Multipoint (MP2MP) via P2MP constructs, A2A, or hub-and-spoke with an ancillary CE hub.

### 2.3 SLOs, SLEs, SLIs, and SLAs (Section 5.1)

- **SLI (Service Level Indicator):** Quantifiable network performance metric (e.g., throughput in bps, one-way delay in ms).
- **SLO (Service Level Objective):** Directly measurable target or range on an SLI per connectivity construct and direction. Common SLOs: **Guaranteed Minimum Bandwidth**, **Guaranteed Maximum Latency** (RFC 7679), **Maximum Permissible Delay Variation (PDV)** (RFC 3393), **Maximum Permissible Packet Loss Ratio** (RFC 7680), and **Availability**.
- **SLE (Service Level Expectation):** Indirectly measurable / unquantifiable customer requirement forming part of the SLA. Common SLEs: **Security** (e.g., MACsec, IPsec RFC 4303), **Geographic Restrictions**, **Maximal Occupancy Level**, **Isolation**, and **Diversity**.
- **SLA (Service Level Agreement):** Contract combining SLOs, SLEs, tolerance bounds, and violation terms.

### 2.4 Slice Composition (Section 5.3)

- **Hierarchical (Recursive):** Slicing an existing network slice across layers or carrier's-carrier hierarchies.
- **Sequential (Horizontal):** Stitching per-domain slices across multiple administrative domains or technologies via NNI SDPs under a coordinator.

## 3. Control & Realization Architecture (Sections 6 & 7)

```text
  [ Customer Higher-Level System / Network Slice Orchestrator ]
                       |  IETF Network Slice Service Interface
                       v  (technology-agnostic: YANG/RESTCONF/NETCONF/gNMI)
        [ IETF Network Slice Controller (NSC) ]
                       |  Network Configuration Interface
                       v  (technology-specific)
             [ Network Controllers (NC) ]
                       |  Device Configuration Interface
                       v
        [ Underlay Network -> Optional Filtered Topology -> NRPs ]
```

- **Network Resource Partition (NRP):** A subset of buffer, queuing, and scheduling resources (work-conserving or non-work-conserving) and policies on a connected set of underlay links. Connectivity constructs map **many-to-one** onto an NRP (a single connectivity construct maps to exactly one NRP).
- **Candidate Realization Technologies:** ACTN Virtual Networks (RFC 8453), Enhanced VPNs, IP/MPLS and Segment Routing packet-marking/aggregation, and Service Function Chaining (RFC 7665 / NSH RFC 8300 / RFC 9491).

## 4. Security, Privacy & IANA Considerations

- **Security (Section 10):** Requires strong authentication, authorization, and auditing on both the Slice Service Interface and Network Configuration Interface; isolation mitigates cross-slice DoS via shared underlay queues or compute; customers needing end-to-end confidentiality against the provider must encrypt traffic themselves (e.g., IPsec).
- **Privacy (Section 11):** Customers MUST NOT be able to discover the existence or sites of other slice customers on the shared underlay.
- **IANA (Section 12):** No IANA actions.
