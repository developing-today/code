# Research Supplement: RFC 9696 -- RIFT Applicability and Operational Considerations

- **Track / Cells**: Track F (`F892-F894`)
- **Batch**: `21513-b675` (`primary-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9696: Routing in Fat Trees (RIFT) Applicability and Operational Considerations](https://www.rfc-editor.org/info/rfc9696/) (DOI: [10.17487/RFC9696](https://doi.org/10.17487/RFC9696))
- **Publication Metadata**: April 2025 | Informational | RIFT WG (RTG Area) | Authors: Y. Wei (Ed.), Z. Zhang, D. Afanasiev, P. Thubert, T. Przygienda

## 1. Executive Scope

RFC 9696 is the operational companion to the base RIFT specification (RFC 9692). It translates RIFT's hybrid link-state (northbound) and distance-vector (southbound) architecture into concrete deployment guidance for Clos and Fat Tree IP fabrics, covering Points of Delivery (PoDs), multi-plane Top-of-Fabric (ToF) rings, horizontal East-West (E-W) protection links, vertical shortcuts, and generalized DAG/DODAG topologies (contrasted with RPL, RFC 6550).

Target deployment environments include hyperscale and enterprise data center fabrics, metro aggregation networks, structured building cabling, internal router switching fabrics, and Broadband Forum CloudCO (TR-384) architectures.

## 2. Topology Protection and South Reflection

RIFT avoids full-fabric flooding by relying on default routes southbound and link-state Topology Information Elements (TIEs) northbound, supplemented by targeted operational mechanisms:

- **Horizontal E-W Links**: Used strictly as last-resort northbound protection links; rings below the ToF tier do not provide general ring-protection semantics.
- **South Reflection**: Enables nodes to detect asymmetric failures without flooding the entire fabric southwards:
  - _Single-link failure_ (RFC 9696 Fig. 4): Detects and mitigates suboptimal routing / bow-tying across spine-leaf boundaries.
  - _Double-link failure_ (RFC 9696 Fig. 5): Prevents 50% black-holing when a spine loses all southbound connectivity to a specific leaf or PoD.

## 3. Zero Touch Provisioning (ZTP) and Miscabling Safeguards

RIFT automates level derivation across Clos tiers while enforcing explicit guardrails against topology inversion:

- **ZTP Role Seeds**: Only Top-of-Fabric nodes require explicit `TOP_OF_FABRIC` configuration; leaf nodes use `LEAF_ONLY` or `LEAF_2_LEAF` flags to prevent a "fallen spine" failure mode (RFC 9696 Fig. 8) where a disconnected spine derives an inverted level below its leaves.
- **Miscabling Detection**: Supports both single-plane and multi-plane miscabling detection using level, PoD, and plane consistency checks, extensible via programmable port-constraint plug-ins for custom wiring matrices.
- **Subnet Mismatch Checks**: Performs adjacency subnet verification analogous to IS-IS to prevent silent L3 misconfigurations on point-to-point fabric links.

## 4. Positive vs. Negative Disaggregation Trade-Offs

| Disaggregation Mode         | Applicable Fabric Topology        | ToF Ring Requirement       | Operational Trade-Off                                                                                                 |
| --------------------------- | --------------------------------- | -------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **Positive Disaggregation** | Non-partitioned single-plane Clos | Not required               | Lower control-plane churn; advertises more-specific prefixes only when a spine retains reachability others lost.      |
| **Negative Disaggregation** | Multi-plane / partitioned Clos    | Requires ToF spanning ring | Handles plane-wide partitioning accurately, but operators must account for transient incast during rapid convergence. |

## 5. Advanced Operational Patterns (Section 5)

1. **Hybrid Mobility vs. Anycast**: Distinguishes mobile host prefixes from anycast services by combining synchronized timestamps (NTP/PTP) with 6LoWPAN Neighbor Discovery / WiND (RFC 8505, RFC 8928).
2. **IPv4 over IPv6 Next-Hops**: Supports IPv4 prefix forwarding over IPv6 fabric next-hops (analogous to RFC 8950) to simplify dual-stack underlay addressing.
3. **Management and Controller Placement**: Covers in-band NMS reachability to ToF loopbacks, dual-homed server attachment, and trade-offs between attaching SDN controllers at ToF nodes (broad north-view) vs. Leaf nodes (edge-local view).
4. **Deterministic IoT Integration**: Discusses pairing RIFT DAG topologies with DetNet Packet Replication, Elimination, and Ordering Functions (PREOF, RFC 8655).
5. **Security and Transport Hardening**:
   - **Key Rollover**: Follows RFC 6518 guidance for hitless cryptographic key rotation on TIEs and LIEs.
   - **TTL/Hop Limit Policy**: Default `TTL/HL=1` confines control packets to single-hop fabric links, whereas `TTL/HL=255` enables Generalized TTL Security Mechanism (GTSM, RFC 5082) to reject off-fabric forged packets before control-plane processing.

## 6. Architecture Takeaways for Spec-Gen and Network Tooling

- **Fabric Validation Checklists**: Automated Clos fabric verifiers should encode `TOP_OF_FABRIC` / `LEAF_ONLY` seed invariants, subnet consistency checks, and single/multi-plane miscabling rules.
- **Disaggregation Policy Selection**: Network spec generators must tie Negative Disaggregation directly to the presence of a ToF spanning ring and include transient incast headroom analysis.
- **Hardening Defaults**: Prefer GTSM (`TTL/HL=255`) on external-facing or multi-tenant fabric boundaries and enforce hitless RFC 6518 key rollover schedules.
