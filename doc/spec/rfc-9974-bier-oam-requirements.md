# RFC 9974: OAM Requirements for the Bit Index Explicit Replication (BIER) Layer

- **Document:** [RFC 9974](https://www.rfc-editor.org/info/rfc9974/)
- **Status:** Informational (IETF Stream; uses BCP 14 normative language in Section 2)
- **Working Group / Area:** BIER / Routing (RTG)
- **Published:** June 2026
- **DOI:** `10.17487/RFC9974`
- **Authors:** G. Mirsky (Ed.), N. Kumar, M. Chen, S. Pallagatti (Ed.)
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

RFC 9974 specifies the Operations, Administration, and Maintenance (OAM)
functional requirements for the Bit Index Explicit Replication (BIER) layer
(RFC 8279). Because BIER replicates multicast packets statelessly using a
BitString header rather than per-flow tree state in transit routers, BIER OAM
mechanisms must support fault management, continuity checking, performance
measurement, and survivability across arbitrary BIER domains without requiring
specific routing underlays.

## 2. Functional Requirements Matrix (Section 2)

RFC 9974 defines 18 normative OAM requirements spanning architecture,
monitoring, measurement, fate-sharing, and fault management:

| Category                 | Core Requirements & Reference Mechanisms                                                                                                                                                                         |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Underlay Independence    | MUST operate over any BIER routing underlay (RFC 8279) without underlay-specific protocol dependencies.                                                                                                          |
| Session Initialization   | MUST support OAM session initialization from any Bit-Forwarding Router (BFR) in the BIER domain or from a centralized controller.                                                                                |
| Operational Modes        | MUST support both proactive (continuous) and on-demand monitoring and measurement.                                                                                                                               |
| Measurement Taxonomy     | MUST support both active and passive performance measurement methods (RFC 7799).                                                                                                                                 |
| BFER Availability        | MUST support proactive monitoring of Bit-Forwarding Egress Router (BFER) reachability/availability (e.g., P2MP BFD with active tail, RFC 9780).                                                                  |
| Continuity Checking      | MUST support downstream path continuity checking from BFIR to BFERs (e.g., BFD, RFC 8562).                                                                                                                       |
| Performance Measurement  | MUST support downstream measurement of throughput, packet loss, delay, and delay variation (RFC 6374), e.g., via STAMP (RFC 8762 / RFC 8972) or Alternate-Marking (RFC 9341 / RFC 9342).                         |
| Downstream Fate-Sharing  | OAM packets MUST share fate with the monitored BIER data flow in the downstream direction (traversing the same nodes, links, and forwarding/QoS treatment, or the highest Class of Service for composite flows). |
| Bidirectional OAM        | Downstream OAM MUST fate-share with the monitored flow; the reverse return path MAY deviate from the downstream BIER path.                                                                                       |
| Path MTU Discovery       | MUST support Path MTU Discovery (PMTUD, RFC 1191) across the BIER domain.                                                                                                                                        |
| Remote Defect Indication | MUST support Remote Defect Indication (RDI) signaling back toward the source/BFIR (e.g., RFC 9780 Section 5).                                                                                                    |
| Defect Notification      | MUST support defect notification mechanisms such as Alarm Indication Signal (AIS, RFC 6427).                                                                                                                     |
| Scoped Fault Messaging   | MUST allow fault management messages to be transmitted from any BFR to any specified subset of BFRs in the BIER domain.                                                                                          |
| Survivability            | MUST integrate with survivability mechanisms including protection switching and restoration.                                                                                                                     |

## 3. Security and IANA Considerations (Sections 3-4)

- **Inherited Security Posture:** BIER OAM inherits the security properties and
  threat model of the BIER architecture (RFC 8279) and BIER encapsulation
  (RFC 8296).
- **Multicast Reply Amplification Mitigation:** Because a single active OAM echo
  request transmitted over BIER can be replicated to many BFERs, simultaneous
  replies create an amplification and control-plane overload vector. Therefore:
  - BIER OAM implementations **MUST rate-limit** active echo request
    transmission.
  - Implementations **MUST control the rate/number** of BIER OAM messages punted
    to the router control plane.
- **IANA Considerations:** RFC 9974 requests no IANA actions.

## 4. Verification Checklist for BIER OAM Designs

- Confirm OAM packet encapsulation and forwarding enforce strict downstream
  fate-sharing (same BitString forwarding path and QoS/CoS queue, or highest CoS
  for composite flows).
- Verify OAM sessions can be initiated both by any BFR and by an external
  controller, and can target arbitrary BFR subsets.
- Confirm proactive continuity checking (e.g., P2MP BFD) and performance
  measurement (STAMP / Alternate-Marking) cover loss, delay, delay variation,
  and throughput without underlay lock-in.
- Verify echo request rate limiting and control-plane punt policing are enforced
  to prevent multicast reply amplification.
