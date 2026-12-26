# Research Supplement: IETF RFC 9572 - Updates to EVPN Broadcast, Unknown Unicast, or Multicast (BUM) Procedures

- **Batch / Track**: `21513-b653` / Track I (`I862-I864`)
- **Primary Source**: IETF RFC 9572, _Updates to EVPN Broadcast, Unknown Unicast, or Multicast (BUM) Procedures_ (Proposed Standard, Z. Zhang, W. Lin, J. Rabadan, K. Patel, A. Sajassi, May 2024; updates RFC 7432)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9572/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

RFC 7432 defines baseline Ethernet VPN (EVPN) procedures for Broadcast, Unknown Unicast, and Multicast (BUM) traffic using Inclusive Multicast Ethernet Tag (IMET) routes, but does not specify full inter-AS/inter-region provider tunnel segmentation or selective multicast (S-PMSI) procedures aligned with modern MVPN designs. RFC 9572 updates RFC 7432 to standardize segmented provider tunnels, selective multicast forwarding, and explicit leaf tracking across Autonomous System (AS) and region boundaries.

## 2. Normative Specification Summary

### 2.1 Inter-AS / Inter-Region I-PMSI Segmentation

- Per-PE Inclusive Provider Multicast Service Interface Auto-Discovery (I-PMSI A-D) routes are **restricted to the local AS** rather than flooded globally across AS boundaries.
- Autonomous System Border Routers (ASBRs) originate **per-region I-PMSI A-D routes** toward external peers to stitch segmented provider tunnels between regions or Autonomous Systems.
- When an ASBR (or ingress node) requires explicit downstream **Leaf A-D routes (EVPN Route Type 11)** from downstream ASBRs or PEs to track tunnel membership, it sets the **`L` (Leaf Information Required) flag to `1`** in the **PMSI Tunnel Attribute (PTA)**.

### 2.2 Capability Signaling and Backward Compatibility

- Upgraded PEs advertise support for the updated RFC 9572 BUM procedures by setting a newly assigned flag bit in the **EVPN Multicast Flags Extended Community** (originally defined in RFC 9251).
- This explicit capability bit allows incremental deployment alongside legacy RFC 7432 PEs without silently blackholing BUM traffic.

### 2.3 Route Distinguisher Constraints for Type 9 and Type 10 NLRI

- For EVPN **Route Type 9** (Per-Region I-PMSI A-D) and **Route Type 10** (S-PMSI A-D) Network Layer Reachability Information (NLRI), the "Route Type specific" field begins with a **Type 1 Route Distinguisher (RD)**.
- The **Administrator sub-field** of that Type 1 RD MUST match the Administrator sub-field used in non-Leaf A-D routes originated by the same advertising router, ensuring unambiguous router correlation across route types.

## 3. Architectural Relevance to `developing-today/code`

1. **Bounded Control-Plane Scaling**: Scoping per-PE I-PMSI A-D routes to the local AS and summarizing at ASBRs prevents $O(N)$ cross-AS route explosion in multi-domain EVPN fabrics.
2. **Explicit Leaf Tracking**: Using PTA `L=1` and Route Type 11 Leaf A-D routes enables targeted provider tunnel replication (such as BIER, P2MP LSPs, or ingress replication) without flooding unselected sites.
3. **Safe Rolling Upgrades**: Capability negotiation via the EVPN Multicast Flags Extended Community provides a clean feature-gating pattern for heterogeneous control planes.

## 4. Verification Checklist for Downstream Implementers

- Verify per-PE I-PMSI A-D routes are not leaked across ASBR boundaries when segmented mode is active.
- Confirm PTA `L=1` triggers Route Type 11 Leaf A-D origination from downstream ASBRs and PEs.
- Validate that Type 9 and Type 10 EVPN NLRI carry a Type 1 RD whose Administrator sub-field matches the advertising router's non-Leaf A-D routes.
- Confirm upgraded PEs set and parse the RFC 9572 capability bit in the EVPN Multicast Flags Extended Community.
