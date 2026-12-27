# RFC 9730 -- Interworking of GMPLS Control and Centralized Controller Systems

- **RFC**: 9730
- **Title**: Interworking of GMPLS Control and Centralized Controller Systems
- **Authors**: H. Zheng (Huawei), Y. Lin (Huawei), Y. Zhao (China Mobile), Y. Xu (CAICT), D. Beller (Nokia)
- **Published**: March 2025
- **Category**: Informational
- **Working Group / Area**: IETF TEAS Working Group / Routing Area (RTG)
- **DOI**: https://doi.org/10.17487/RFC9730
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9730/
- **Related Specifications**: RFC 3945 (GMPLS Architecture), RFC 3473 (GMPLS RSVP-TE), RFC 4202/4203/5307 (GMPLS Routing), RFC 4204 (LMP), RFC 4655/5440/8231/8281/8685 (PCE/PCEP/H-PCE), RFC 4872/4873/8271 (GMPLS Recovery/FRR), RFC 5150 (LSP Stitching), RFC 5623/6001/6107/8282 (Multi-Layer/H-LSP), RFC 8453 (ACTN), RFC 8795 (TE Topology YANG)

## 1. Purpose and Scope

RFC 9730 outlines how a distributed Generalized Multiprotocol Label Switching (GMPLS, RFC 3945) control plane complements and interworks with a centralized SDN controller hierarchy (such as ACTN, RFC 8453, or ABNO, RFC 7491) in transport networks. Rather than replacing distributed GMPLS signaling with purely centralized per-node configuration, a Provisioning Network Controller (PNC) delegates intra-domain signaling to GMPLS while a Multi-Domain Service Coordinator (MDSC) orchestrates end-to-end multi-domain and multi-layer connectivity.

## 2. Architecture and Controller Roles

RFC 9730 defines explicit controller terminology for hybrid GMPLS and non-GMPLS deployments:

- `Controller(G)`: Domain controller (PNC) managing a GMPLS-enabled domain via IGP listening, PCEP (RFC 5440), and/or NETCONF/YANG (RFC 6241, RFC 8795).
- `Controller(N)`: Domain controller managing a non-GMPLS domain purely via NETCONF/YANG and/or PCEP.
- `H-Controller(G|N)` / `L-Controller(G|N)`: Higher-layer and lower-layer domain controllers in multi-layer networks.
- `Orchestrator(MD)` / `Orchestrator(ML)`: Multi-domain or multi-layer orchestrator (MDSC) communicating with PNCs over RESTCONF/YANG (MPI).

## 3. Protocol Building Blocks

- **Discovery**: Link Management Protocol (LMP, RFC 4204) manages control channels, verifies data-link connectivity, and correlates TE link properties.
- **Routing and Topology Collection**:
  - Distributed: OSPF-TE (RFC 3630, RFC 4203; OTN RFC 7138, WSON RFC 7688, Flexi-Grid RFC 8363) and IS-IS-TE (RFC 5305, RFC 5307, RFC 7074). Controllers may passively listen to IGP flooding or use PCEP-LS / NETCONF notifications with RFC 8345 and RFC 8795 YANG topology models.
- **Path Computation**:
  - Ingress node CSPF using local TED (RFC 3473), controller-based computation over abstracted topologies, or stateful PCE (RFC 8231) with PCE-initiated LSPs (`PCInitiate`, RFC 8281) and H-PCE (RFC 8685).
- **Signaling**: GMPLS RSVP-TE (RFC 3209, RFC 3473; OTN RFC 7139, WSON RFC 7689, Flexi-Grid RFC 7792).

## 4. Interworking Scenarios (Section 8)

### 4.1 Multi-Domain Service Provisioning (Section 8.2)

1. **With End-to-End RSVP-TE Session** (all domains MUST be GMPLS):
   - _Single E2E RSVP-TE session_: `Controller(G)` triggers the source node (e.g., via `PCInitiate` or NETCONF/YANG) to signal end-to-end RSVP-TE.
   - _LSP Stitching (RFC 5150)_: Source node signals an E2E RSVP-TE session that stitches per-domain LSP segments (S-LSPs) pre-provisioned or dynamically created by each `Controller(G)`.
2. **Without End-to-End RSVP-TE Session** (supports mixed GMPLS and non-GMPLS domains):
   - Each domain controller creates its own path segment (with asymmetrical client-mapping / cross-connect segments at source and destination domains).
   - Inter-domain labels are assigned either by NEs (stitching label via BRPC RFC 5441 / H-PCE RFC 8685 `PCInitiate`) or by `Orchestrator(MD)` using topology YANG available-label lists and PCEP label EROs.

### 4.2 Multi-Layer Service Provisioning (Section 8.3)

- **Path Computation and Control Models (Table 1, RFC 5623)**: Because each layer has its own PCE (`H-Controller` as PCE Hi, `L-Controller` as PCE Lo, `Orchestrator(ML)` as VNTM), Single-PCE is N/A. Typical interworking uses `NMS-VNTM cooperation (integrated flavor)` with Multiple PCE with inter-PCE, or `NMS-VNTM cooperation (separate flavor)` with Multiple PCE without inter-PCE.
- **Cross-Layer H-LSP Creation (RFC 5212, RFC 6107)**:
  - _Static (pre-provisioned)_: `Orchestrator(ML)` directs `L-Controller` to create the lower-layer H-LSP before higher-layer LSPs use it.
  - _Dynamic (triggered)_: Requires GMPLS in both layers; `H-Controller(G)` sends `PCInitiate` with at least two EROs (RFC 8282 Section 4.3), triggering dual-layer signaling (RFC 6001) and `PCRpt` reporting to `L-Controller(G)`.
- **Link Discovery**: Advertised as a Forwarding Adjacency LSP (FA-LSP, RFC 4206) under a shared GMPLS instance, or discovered via LMP (RFC 4204) across separate instances.

### 4.3 Recovery and Controller Reliability (Sections 8.4--8.5)

- **Span Protection**: Handled natively by GMPLS LMP/routing/signaling with no new controller requirements.
- **LSP Protection**: Controller computes disjoint working/protecting paths; distributed APS (ITU-T G.808.1, RFC 7271, RFC 8234) or GMPLS Notify (RFC 4872/4873) executes fast switchover.
- **Single- and Multi-Domain Restoration**: Controller computes/refreshes pre-planned shared-mesh or full-rerouting alternate paths so stored backup paths never go stale. Multi-domain recovery supports E2E rerouting, intra-domain segment rerouting (RFC 4873), and controller-coordinated inter-domain rerouting.
- **Fast Reroute (FRR)**: Controller can compute detour/bypass paths (encoded via Secondary ERO, RFC 4873) while the Point of Local Repair (PLR) executes distributed sub-50ms switchover (RFC 4090, RFC 8271).
- **Controller Reliability**: Disconnection or shutdown of a controller MUST NOT disrupt active data-plane traffic or pre-established protection switching.

## 5. Manageability, Security, and IANA Considerations

- **IANA Actions**: None.
- **Security**: Protect controller-to-NE and inter-controller interfaces with TLS 1.3 (RFC 8446) and certificate-based enrollment (EST, RFC 7030), harden controllers against DoS/MITM/unauthorized access via firewalls and IDS/IPS, encrypt data in transit, and monitor Indicators of Compromise (IoCs, RFC 9424).
