# RFC 9889: Realization of Network Slices for 5G Networks Using Current IP/MPLS Technologies

- **Status:** Informational (November 2025)
- **IETF Stream / WG / Area:** IETF / TEAS Working Group / RTG Area
- **Authors:** K. Szarkowicz (Ed.), R. Roberts (Ed.), J. Lucek, M. Boucadair (Ed.), LM. Contreras
- **DOI:** `10.17487/RFC9889`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9889/>
- **Full Text Reference:** <https://datatracker.ietf.org/doc/rfc9889/>
- **Related Standards:** RFC 9543 (IETF Network Slices Framework), RFC 4364 (BGP/MPLS IP VPNs), RFC 4664 (L2VPN Framework), RFC 2475 (Diffserv), RFC 2698 / RFC 4115 (Two-Rate Three-Color Markers), RFC 7608 / BCP 198 (IPv6 Prefix Length), RFC 8341 (NACM), RFC 8641 (YANG Push), RFC 9350 (IGP Flex-Algo), RFC 9375 (Network Performance Measurement), RFC 9834 (ACaaS), RFC 9835 (Attachment Circuits)

## 1. Purpose and Scope

RFC 9889 describes a pragmatic realization of RFC 9543 Network Slices over existing IP/MPLS transport networks to interconnect 5G Radio Access Network (RAN) and Core Network (CN) components (Service Demarcation Point Types 3 and 4, operating over a single "base Network Resource Partition" / base NRP). The design relies strictly on deployed IP/MPLS control-plane, forwarding-plane, QoS, and traffic-engineering technologies without requiring new protocol extensions.

## 2. Four Core IP/MPLS Building Blocks (Section 3.7)

1. **Logical Service Separation:** L2VPN (RFC 4664: VPLS, VPWS, EVPN) and/or L3VPN (RFC 4364) service instances isolate customer/slice addressing, routing, and forwarding tables.
2. **Fine-Grained Resource Control at PEs:**
   - **Inbound:** Single-rate two-color (1r2c, RFC 2475) or two-rate three-color (2r3c, RFC 2698 / RFC 4115) policers enforcing Committed Information Rate (CIR) and Peak Information Rate (PIR) per slice or per QoS class.
   - **Outbound:** Weighted fair/deficit round-robin queuing, strict-priority scheduling, and traffic shaping toward customer-facing interfaces.
3. **Coarse-Grained Flat QoS on Transit Links:** Transit routers run a single base NRP with up to 8 hardware queues (TN QoS Classes) signaled via the outer 3-bit MPLS Traffic Class (TC) field or 6-bit IPv6/SRv6 DSCP field.
4. **Capacity Planning and Management:** Proactive link-utilization monitoring, traffic-matrix forecasting, and transport capacity augmentation keep transit congestion bounded across slices sharing the base NRP.

## 3. Orchestration and 5G-to-Transport Mapping (Sections 3.3-3.6)

- **Orchestration Stack:** A 5G Network Slice Orchestrator (NSO) coordinates 3GPP RAN/CN domains, Customer Site Orchestration, and the RFC 9543 Network Slice Controller (NSC). The NSC consumes the Network Slice Service Model (NSSM) and Attachment Circuit models (ACaaS RFC 9834, AC RFC 9835).
- **Mapping Cardinalities:**
  - **1-to-N:** One 5G slice maps to multiple Transport Network Slices (e.g., separate control-plane and user-plane slices, or distinct RAN/CN segments).
  - **M-to-1:** Multiple 5G slices share a single Transport Network Slice (e.g., common control plane `TNS-CP` shared across slices while subsequent slices instantiate dedicated user planes `TNS-UP`, with the initial slice typically eMBB `SST=1`).
  - **M-to-N:** Composite mappings combining shared control-plane transport with dedicated or grouped user-plane slices.

## 4. Domain Handoff Mechanisms (Section 4)

| Handoff Type           | Mechanism                                                                                                                                                                                   | Operational Notes                                                                          |
| :--------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------- |
| **VLAN / QinQ**        | 802.1Q or 802.1ad tags mapped at PE via local SDP mapping tables                                                                                                                            | Straightforward demarcation to L2VPN/L3VPN ACs; requires tag coordination per SDP.         |
| **IP Handoff**         | Map S-NSSAI to IP prefix, DSCP, or SRv6 locator; or embed 32-bit S-NSSAI (8-bit SST + 24-bit SD) in lower 32 bits of an NF IPv6 `/96` (Appendix A, BCP 198 / RFC 7608)                      | Avoids per-slice L2 VLAN sprawl; requires strict IPv6 addressing plan discipline.          |
| **MPLS Label Handoff** | RFC 4364 Inter-AS Option A (back-to-back VRF), Option B (eBGP VPNv4/v6 with BGP communities and Route Targets), or Option C (SAFI-4 labeled unicast + non-overlapping service label ranges) | Scales multi-domain/multi-operator slice stitching across RAN, backhaul, and core domains. |

## 5. QoS and Underlay Models (Sections 5-6)

- **5QI-Unaware Model:** The entire 5G slice maps to a single TN QoS Class and a single underlay path. Simple to operate when a slice carries homogeneous traffic.
- **5QI-Aware Model:** 5G QoS Identifiers (5QIs) mapped to outer DSCP values at 5G Network Functions are classified at the PE into up to 8 TN QoS Classes and steered onto multiple differentiated underlays (RSVP-TE, SR-TE, or IGP Flex-Algo RFC 9350). Supports per-class or hierarchical ingress policing.

## 6. Underlay Bandwidth Management Schemes (Section 7)

1. **Scheme 1 -- Shortest Path First (SPF):** Relies on IGP metrics, latency metrics, or Flex-Algo without explicit bandwidth reservations. Relies on capacity planning and flat transit QoS.
2. **Scheme 2 -- TE Paths with Fixed Controller Reservations:** A central controller sums inter-DC / inter-site slice traffic matrices and reserves explicit bandwidth along RSVP-TE or SR-TE paths.
3. **Scheme 3 -- TE Paths without Fixed Reservations:** Uses dynamic auto-bandwidth adjustment or telemetry-driven congestion avoidance to reroute TE paths around hot links without static per-slice reservations.

## 7. OAM, Security, and IANA Considerations (Sections 8-11)

- **OAM:** Correlates per-slice transport telemetry using L3NM/L2NM `parent-service-id`, active/passive Performance Measurement (RFC 9375), and streaming telemetry via YANG Push (RFC 8641).
- **Security:** NSC northbound and southbound management interfaces MUST authenticate over NETCONF/RESTCONF on SSH, TLS, or QUIC and enforce role-based access via NACM (RFC 8341). When a Service Level Expectation (SLE) requires link-layer confidentiality, MACsec on underlay links provides encryption.
- **IANA Considerations:** RFC 9889 defines **no IANA actions**.

## 8. Architecture Checklist

- [ ] Select L2VPN/L3VPN service isolation and PE ingress/egress policing (1r2c/2r3c) + shaping profiles.
- [ ] Map 5G slices (eMBB `SST=1`, shared `TNS-CP`, dedicated `TNS-UP`) to RFC 9543 NSSM/AC models.
- [ ] Choose VLAN/QinQ, IP/IPv6-S-NSSAI, or MPLS Option A/B/C domain handoff per SDP.
- [ ] Decide 5QI-unaware vs. 5QI-aware classification across up to 8 TN QoS Classes and select Bandwidth Scheme 1, 2, or 3.
- [ ] Wire `parent-service-id` OAM correlation (RFC 9375, RFC 8641), NACM (RFC 8341), and optional MACsec SLE protection.
