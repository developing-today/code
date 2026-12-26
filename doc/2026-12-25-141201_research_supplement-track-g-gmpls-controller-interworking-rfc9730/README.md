# Track G Research Supplement (G901-G903): Interworking of GMPLS Control and Centralized Controller Systems (RFC 9730)

- **Batch**: `21513-b682` (`offset-producer-seat`)
- **Track / Items**: Track G (`G901`, `G902`, `G903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9730 - Interworking of GMPLS Control and Centralized Controller Systems](https://www.rfc-editor.org/info/rfc9730/) (March 2025, Informational, TEAS WG / RTG Area, Authors: H. Zheng, Y. Lin, Y. Zhao, Y. Xu, D. Beller, DOI: https://doi.org/10.17487/RFC9730)

## 1. G901: Hybrid Control Plane Architecture and Protocol Options

RFC 9730 defines how distributed GMPLS control planes (RFC 3945) complement centralized SDN controller hierarchies such as ACTN (RFC 8453: MDSC + PNC + CNC) and ABNO (RFC 7491) in optical and TDM transport networks. Rather than replacing distributed NE signaling, a domain controller (`Controller(G)` for GMPLS domains; `Controller(N)` for non-GMPLS domains) delegates hop-by-hop LSP establishment inside a GMPLS domain to the ingress NE while maintaining global multi-domain visibility.

### Core Protocol Building Blocks (Sections 4-7)

- **Discovery**: Link Management Protocol (LMP, RFC 4204) verifies data-link connectivity and correlates TE link properties between adjacent NEs.
- **Routing & Topology Sync**: OSPF-TE (RFC 4203, plus OTN RFC 7138, WSON RFC 7688, flexi-grid RFC 8363) and IS-IS-TE (RFC 5307 / RFC 7074) flood link state; controllers collect topology passively via IGP/PCEP-LS or actively via NETCONF (RFC 6241) / RESTCONF (RFC 8040) using YANG topology models (RFC 8345, RFC 8795).
- **Path Computation**: Combines controller-level computation, ingress-node CSPF (RFC 3473), and stateful PCE (RFC 8231) with PCE-initiated LSPs (`PCInitiate`, RFC 8281).
- **Signaling**: RSVP-TE (RFC 3473, plus OTN RFC 7139, WSON RFC 7689, flexi-grid RFC 7792) executes distributed label allocation along the domain path.

## 2. G902: Multi-Domain and Multi-Layer Service Provisioning

### Multi-Domain Provisioning Modes (Section 8.2)

| Provisioning Mode                                                 | Domain Requirements                                                                                                     | Inter-Domain Label Handling                                                                                                                               |
| :---------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **End-to-End RSVP-TE (Single Session or RFC 5150 LSP Stitching)** | All traversed domains must run GMPLS/RSVP-TE.                                                                           | Border nodes exchange inter-domain link labels via RSVP-TE (triggered by `PCInitiate` or NETCONF/YANG at source node).                                    |
| **Per-Domain Path Segments (No E2E RSVP-TE)**                     | Supports mixed GMPLS (`Controller(G)`) and non-GMPLS (`Controller(N)`) domains using asymmetrical source/dest segments. | Assigned either by NEs via BRPC (RFC 5441) / H-PCE (RFC 8685) stitching labels, or centrally by `Orchestrator(MD)` using YANG topology + PCEP label EROs. |

### Multi-Layer Coordination (Section 8.3)

Applying RFC 5623, `H-Controller` and `L-Controller` act as `PCE Hi` and `PCE Lo`, while `Orchestrator(ML)` serves as the Virtual Network Topology Manager (VNTM). Because each layer has its own PCE, Single-PCE computation is N/A; the primary operational modes are **NMS-VNTM cooperation (integrated or separate flavor)**. Lower-layer Hierarchical LSPs (H-LSPs, RFC 6107) are established either statically (pre-provisioned by `L-Controller`) or dynamically (triggered by higher-layer RSVP-TE via multi-ERO `PCInitiate`, RFC 8282 and RFC 6001), with resulting links discovered via FA-LSP routing (RFC 4206) or LMP.

## 3. G903: Hybrid Recovery, Controller Reliability, and Security

- **Protection & Restoration Split (Section 8.4)**: Centralized controllers compute globally disjoint working/protecting paths and continuously refresh pre-computed alternate routes as network state changes (eliminating stale headend backups), while distributed mechanisms (APS G.808.1 / RFC 7271 / RFC 8234, GMPLS Notify RFC 4872 / RFC 4873, and PLR Fast Reroute RFC 4090 / RFC 8271) execute fast data-plane switchover. Multi-domain failures escalate from intra-domain segment rerouting via `PCRpt` and ACTN MPI to `Orchestrator(MD)` for cross-domain bypasses.
- **Controller Reliability & Security (Sections 8.5 & 10)**: Existing provisioned services and pre-established protection paths MUST continue carrying traffic if a controller disconnects or shuts down. Security relies on TLS 1.3 (RFC 8446), EST certificate enrollment (RFC 7030), IDS/IPS hardening against controller DoS/MITM, and Indicators of Compromise (RFC 9424). RFC 9730 has no IANA actions.
