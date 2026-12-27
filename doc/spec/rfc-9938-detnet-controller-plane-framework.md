# RFC 9938: A Framework for the Deterministic Networking (DetNet) Controller Plane

- **RFC:** [RFC 9938](https://www.rfc-editor.org/info/rfc9938/)
- **Title:** A Framework for the Deterministic Networking (DetNet) Controller Plane
- **Status:** Informational (IETF Stream)
- **Working Group / Area:** DETNET WG / Routing Area (RTG)
- **Published:** March 2026
- **Authors:** A. Malis (Independent), X. Geng, Ed. (Huawei), M. Chen (Huawei), B. Varga (Ericsson), CJ. Bernardos (UC3M)
- **DOI:** `10.17487/RFC9938`
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9938 provides an architectural framework for the **DetNet Controller Plane**, which unifies the DetNet control plane and management plane in accordance with RFC 8655 (Section 4.4.2) and RFC 7426. It consolidates controller-plane requirements drawn from RFC 8655, RFC 8938, RFC 9055, and RFC 9551 without defining wire-level protocol extensions.

## 2. Controller Plane Requirements (Section 2)

### 2.1 Control Plane Requirements

- Dynamic DetNet flow instantiation, modification, and deletion, including explicit paths, bandwidth/buffer/queuing resource reservations, TSN sub-network links, and bidirectional flows.
- Flow aggregation and de-aggregation into Flow Aggregates (FAs).
- Support for end-application APIs (DetNet UNI), centralized SDN control, and distributed signaling.
- MPLS S-Label, F-Label, and A-Label allocation (RFC 8964).
- Configuration of Packet Replication, Elimination, and Ordering Functions (**PREOF**).
- Time-synchronized bounded-latency queuing parameters (RFC 9320), topology/capability advertisement, and per-node flow-identification provisioning.

### 2.2 Management Plane and Security Requirements

- Proactive and on-demand Performance Measurement (PM), Continuity Check (CC), Connectivity Verification (CV), and PREOF testing (RFC 9551).
- Converged operation alongside non-DetNet traffic and deterministic recovery from topology faults.
- Security properties per RFC 9055: signaling integrity and authenticity, controller anti-impersonation, resilience against single-component compromise, and timely control-plane message delivery.

## 3. Control Plane Architectures (Section 3)

| Architecture                | Topology & Path Computation                                                 | Flow Signaling & State Provisioning                                                                |
| --------------------------- | --------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| **Fully Distributed**       | IGP topology and DetNet capability discovery                                | DetNet UNI + RSVP-TE `PATH` / `RESV` signaling                                                     |
| **Fully Centralized (SDN)** | Centralized controller maintains global topology                            | Northbound API/UNI -> controller via NETCONF/YANG (DetNet YANG, RFC 9633) and/or PCE-CC (RFC 8283) |
| **Hybrid**                  | Controller collects topology via IGP / BGP-LS (RFC 9552) and computes paths | Controller configures PREOF/node state and delegates path signaling to ingress RSVP-TE             |

## 4. Core Mechanisms and Data-Plane Considerations (Section 4)

- **Explicit Paths and Resource Reservation:** Computed via CSPF or centralized PCE using worst-case traffic specifications (`Interval`, `MaxPacketsPerInterval`, `MaxPayloadSize` per RFC 9016).
- **PREOF Coordination:** Coordinated across multi-path "LSP graphs" to eliminate single points of failure while bounding delay variation.
- **Data Planes:**
  - _Legacy MPLS:_ Uses LDP, RSVP-TE, or BGP for label distribution alongside DetNet S/F/A labels.
  - _Legacy IP:_ Simpler 6-tuple flow identification without native PREOF support.
  - _Segment Routing:_ SR-MPLS (RFC 8660) and SRv6 (RFC 8754 / RFC 8986) encode explicit paths in packet headers, reducing per-flow state in core transit nodes.
- **Encapsulation and Metadata Discovery:** Control plane advertises supported sequencing and timestamping capabilities.

## 5. Management Plane (OAM), Multi-Domain, and IANA (Sections 5 - 7)

- **OAM and PM:** Passive performance measurement (such as IOAM, RFC 9197) is strongly preferred over Active PM (which is reserved for commissioning and troubleshooting to avoid perturbing bounded latency). Connectivity Fault Management follows RFC 9551, RFC 9634, and RFC 9546.
- **Multi-Domain Collaboration:** Inter-domain Controller Plane Functions (CPFs) collaborate via authenticated PCE discovery and RAW Path Local Repairs (PLRs).
- **IANA Considerations (Section 7):** This document has no IANA actions.
