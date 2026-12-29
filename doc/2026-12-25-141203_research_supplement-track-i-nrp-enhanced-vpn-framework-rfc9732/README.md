# Track I Research Supplement (I901-I903): A Framework for NRP-Based Enhanced Virtual Private Networks (RFC 9732)

- **Batch**: `21513-b682` (`offset-producer-seat`)
- **Track / Items**: Track I (`I901`, `I902`, `I903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9732 - A Framework for NRP-Based Enhanced Virtual Private Networks](https://www.rfc-editor.org/info/rfc9732/) (March 2025, Informational, TEAS WG / RTG Area, Authors: J. Dong, S. Bryant, Z. Li, T. Miyasaka, Y. Lee, DOI: https://doi.org/10.17487/RFC9732)

## 1. I901: Requirements and Layered NRP-Based Architecture

RFC 9732 defines how overlay VPNs (L2VPN RFC 4664, EVPN RFC 7432, L3VPN RFC 4364, pseudowires RFC 3985) integrate with underlay **Network Resource Partitions (NRPs)** (defined in RFC 9543) to deliver **Enhanced VPNs** with explicit Service Level Objectives (SLOs: guaranteed max packet loss, max latency, bounded jitter) and Service Level Expectations (SLEs: traffic isolation and controlled-load limited interaction per RFC 2211).

### Layered Model and Scalable Aggregation (Sections 3-4)

1. **Physical Network Infrastructure**: Partitions link and node buffer/queuing/scheduling resources into virtual links and virtual nodes.
2. **NRP Layer**: Associates a subset of partitioned underlay resources with a dedicated or shared logical topology.
3. **Enhanced VPN Overlay Layer**: Maps one or **many** enhanced VPN services onto a shared NRP. Aggregating services with matching SLA profiles onto common NRPs prevents 1:1 per-service state explosion in the network core.
4. **Centralized Control & Management Plane**: Coordinates NRP planning, resource allocation, non-disruptive in-place lifecycle changes, and closed-loop SLA optimization.

## 2. I902: Candidate Data, Control, and Management Plane Technologies

| Plane / Layer                     | Candidate Technologies & Trade-Offs (Section 5)                                                                                                                                                                                                                   |
| :-------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **L2 Resource Partitioning**      | **FlexE** (fixed-bandwidth hard link channels, no cross-channel sharing), **Dedicated Queues** (overcomes Diffserv's 8-class MPLS TC limit), and **IEEE TSN** (time-slot scheduling; carried over L3 via DetNet).                                                 |
| **L3 Encapsulation & Forwarding** | **DetNet** (RFC 8655 / RFC 8939 / RFC 8964 for bounded latency and packet replication/elimination), **MPLS-TE** (RFC 3209, high core state), **Segment Routing** (SR-MPLS RFC 8660 / SRv6 RFC 8986 with resource-aware SIDs), or dedicated IPv6 NRP Resource IDs. |
| **Non-Packet Underlay**           | Optical transport provides native physical isolation and deterministic jitter, best amortized across grouped enhanced VPNs sharing an NRP.                                                                                                                        |
| **Control Plane**                 | Hybrid model: IGP/BGP-LS (RFC 9552) for topology/resource collection, PCE (RFC 4655) for path computation, and SR Policy (RFC 9256) or RSVP-TE for path binding.                                                                                                  |
| **Management & Service Models**   | Customer-facing L3SM (RFC 8299), L2SM (RFC 8466), ACTN VN (RFC 9731); operator-facing L3NM (RFC 9182), L2NM (RFC 9291), SAPs (RFC 9408), PM (RFC 9375), plus RFC 9543 Network Slice and NRP YANG models.                                                          |

## 3. I903: Network Slice Realization, Scalability, Resiliency, and Security

- **4-Stage Slice Realization (Section 6)**: (1) NRP Planning by centralized controller, (2) NRP Creation allocating forwarding resources and data-plane Resource IDs, (3) Network Slice Service Provisioning mapping overlay VPN SDPs to an NRP, and (4) Edge classification and traffic steering over NRP TE or shortest paths.
- **Scalability Trade-Offs (Section 7)**: Balances packet-header overhead and SR Maximum SID Depth (MSD, RFC 8491; mitigated by Binding SIDs and SRv6 CSID compression) against RSVP-TE core state (RFC 8370 / RFC 8577) and SDN controller bottlenecks/SPOFs.
- **Resiliency, OAM, Telemetry, and Security (Sections 8-11)**: Explicit routing enables atomic headend path transitions, while micro-loop prevention protects high-priority traffic during best-effort reconvergence; OAM packets MUST fate-share with NRP service traffic, paired with RFC 9232 network telemetry. Crucially, RFC 9732 warns that NRP isolation does **not** add cryptographic privacy beyond conventional VPNs -- tenants requiring confidentiality MUST apply end-to-end encryption, and operators must monitor for cross-tenant burst-delay attacks. No IANA actions.
