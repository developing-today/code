# RFC 9732 -- A Framework for NRP-Based Enhanced Virtual Private Networks

- **RFC**: 9732
- **Title**: A Framework for NRP-Based Enhanced Virtual Private Networks
- **Authors**: J. Dong (Huawei), S. Bryant (University of Surrey), Z. Li (China Mobile), T. Miyasaka (KDDI), Y. Lee (Samsung)
- **Published**: March 2025
- **Category**: Informational
- **Working Group / Area**: IETF TEAS Working Group / Routing Area (RTG)
- **DOI**: https://doi.org/10.17487/RFC9732
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9732/
- **Related Specifications**: RFC 9543 (IETF Network Slices Framework), RFC 8402/8660/8986/9256 (SR/SR-MPLS/SRv6/SR Policy), RFC 8655/8939/8964 (DetNet), RFC 8453 (ACTN), RFC 9731 (VN YANG), RFC 9182/9291 (L3NM/L2NM), RFC 9375 (VPN PM YANG), RFC 9408 (SAP YANG), RFC 9232 (Network Telemetry)

## 1. Purpose and Scope

RFC 9732 defines an architectural framework for Enhanced Virtual Private Networks (enhanced VPNs) built by integrating overlay VPNs with underlay Network Resource Partitions (NRPs, RFC 9543). NRP-based enhanced VPNs deliver quantifiable performance guarantees (bounded latency, bounded jitter, low/zero packet loss, assured bandwidth) and traffic isolation across shared operator infrastructure, serving as a primary realization mechanism for RFC 9543 network slices (including 5G transport network slices) and standalone high-SLA VPN services.

## 2. Core Terminology and Service Spectrum

- **VPN**: Overlay multi-tenancy connectivity service (L3VPN RFC 4364, L2VPN RFC 4664, EVPN RFC 7432, PWE3 RFC 3985).
- **NRP (RFC 9543)**: A subset of buffer, queuing, and scheduling resources and associated policies on a connected set of underlay links, paired with a dedicated or shared logical network topology.
- **NRP-Based Enhanced VPN**: Tight integration of an overlay VPN with an underlay NRP; multiple enhanced VPNs with matching SLA profiles may be aggregated onto a single NRP for scalability.
- **Four Illustrative Service Tiers**:
  1. _Best effort_ (standard VPN connectivity).
  2. _Assured bandwidth_ (scalable bandwidth commitment without per-VPN RSVP-TE explosion).
  3. _Guaranteed latency_ (strict upper bound on edge-to-edge delay using TSN, FlexE, or DetNet).
  4. _Enhanced delivery_ (minimizing/eliminating failure-induced packet loss via multi-path packet replication/duplication).
- **Isolation vs. Limited Interaction**: Distinguishes strict tenant traffic isolation (preventing cross-tenant visibility or leakage) from controlled-load limited interaction (RFC 2211), where bursts or changes in other services do not degrade the enhanced VPN below its contracted SLOs/SLEs.

## 3. Layered Architecture and Planes (Section 4)

The architecture spans three planes over partitioned physical infrastructure:

1. **Enhanced Data Plane**: Provides latency/jitter/loss bounds, resource isolation, and packet-to-NRP association (via resource-aware SR segments or dedicated NRP Resource IDs). Supports IP and Ethernet (PW over MPLS RFC 4448, L2TPv3 RFC 3931/4719) payloads and MP2MP or P2P connectivity.
2. **Hybrid Control Plane**: Combines a centralized controller (for NRP resource planning, global optimization, and SR policy/resource provisioning) with distributed protocols (IGP, BGP-LS RFC 9552, PCE RFC 4655, RSVP-TE RFC 3209, SR RFC 8665/8667/9085) for scalability and fast failure recovery.
3. **Management Plane, OAM, and Telemetry**: Supports non-disruptive lifecycle operations (creation, in-place modification, closed-loop SLA optimization, decommissioning) using customer models (L3SM RFC 8299, L2SM RFC 8466, ACTN VN RFC 9731), network models (L3NM RFC 9182, L2NM RFC 9291, SAP RFC 9408, PM RFC 9375), NRP-aligned OAM (following identical paths/resources as service traffic), and forwarding/control/management telemetry (RFC 9232).

## 4. Candidate Technologies (Section 5)

- **L2 Forwarding Partitioning**:
  - _FlexE_: Fixed-bandwidth point-to-point channelization and link bonding (link-local; requires downstream queuing separation).
  - _Dedicated Queues_: Per-NRP input/output queues overcoming Diffserv/MPLS 8-class limitations (RFC 2475/4594).
  - _IEEE TSN_: Scheduled time-slot forwarding for deterministic L2 delay; carried across L3 via DetNet.
- **L3 Encapsulation and Forwarding**:
  - _DetNet (RFC 8655/8939/8964)_: Packet replication/elimination and bounded latency without TCP retransmission.
  - _MPLS-TE (RFC 2702/3209)_: End-to-end bandwidth reservations (scalability mitigated by RFC 8370 / RFC 8577).
  - _Segment Routing (SR-MPLS RFC 8660 / SRv6 RFC 8986)_: Stateless core forwarding with resource-aware SIDs and binding SIDs; SRv6 header compression mitigates MSD limits (RFC 8491).
  - _Non-Packet (Optical) Underlays_: Physical isolation and predictable latency at higher dedicated resource cost, amortizable across grouped services.

## 5. Network Slice Realization, Scalability, and Security

- **Slice Realization Workflow (Section 6)**: Map RFC 9543 SDPs to CE/PE endpoints -> (1) NRP planning -> (2) NRP creation & forwarding-plane resource/ID allocation -> (3) Overlay VPN provisioning and NRP mapping -> (4) Edge classification and traffic steering.
- **Scalability and Resiliency (Sections 7--8)**: Aggregate enhanced VPNs onto shared NRPs to bound router state; balance SR header stack depth against per-path core state; handle path migration packet reordering, micro-loop avoidance, and sub-50ms FRR / DetNet N+1 protection.
- **IANA Actions**: None.
- **Security Considerations**: Cross-tenant traffic bursts can attack latency-bound SLAs (making continuous SLA monitoring a security signal); tenant existence and site membership MUST remain hidden from other tenants; NRP isolation does NOT guarantee cryptographic confidentiality, so tenants requiring privacy MUST apply end-to-end encryption.
