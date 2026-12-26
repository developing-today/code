# RFC 9968: Report from the IAB Workshop on the Next Era of Network Management Operations (NEMOPS)

- **RFC:** [RFC 9968](https://www.rfc-editor.org/info/rfc9968/)
- **DOI:** `10.17487/RFC9968`
- **Status:** Informational (IAB Stream)
- **Published:** May 2026
- **Authors:** W. Hardaker, D. Dhody
- **Tracking:** `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Overview

RFC 9968 reports the proceedings, operator survey insights, and consensus takeaways from the IAB Workshop on the **Next Era of Network Management Operations (NEMOPS)**, held online December 3-5, 2024. Building on the 2002 IAB Network Management Workshop ([RFC 3535](https://www.rfc-editor.org/info/rfc3535)), which catalyzed NETCONF (RFC 6241), YANG (RFC 7950), RESTCONF (RFC 8040), and CORECONF, NEMOPS reviewed two decades of operational experience, identified barriers to adoption, and formulated an action plan for the IETF and IRTF.

Workshop views are those of participants and do not necessarily represent formal IAB positions.

## 2. Workshop Structure and Operator Survey (Sections 2-3)

Pre-workshop outreach spanned RIPE, NANOG, APRICOT, LACNIC, and AutoConn alongside an operator survey and 20 submitted position papers. Discussions spanned three themed days:

- **Session I -- Past (Lookback and Analysis):** Reviewed the shift away from CLI/SNMP/MIBs, emphasized moving from device-level to network/service-level configuration with four key properties (**Composable**, **Declarative**, **Reproducible**, **Verifiable**), and drew lessons from Net-SNMP (simplicity for both toolkit vendors and operators), CORECONF (CBOR for constrained/IoT nodes), and OpenConfig (fast iteration, open-source tooling, implementation-driven modeling).
- **Session II -- Present (Identified Problems and Requirements):** Highlighted operator survey findings -- Ansible and CLI remain the most popular configuration tools, NETCONF is the preferred configuration protocol, and Prometheus and SNMP dominate monitoring. Operators stressed operational state/observability for closed-loop automation (e.g., YANG-Push "on-change", RFC 9196), multi-vendor model divergence, lack of open-source client tooling/libraries, and agile incremental standards delivery.
- **Session III -- Future (Solutions, Recommendations, Next Steps):** Explored Semantic Web / Knowledge Graph integration across heterogeneous telemetry silos (BMP, IPFIX, YANG), RESTCONF+JSON with YANG-Push Lite and NMDA, **off-box data/protocol model adapters** in shared repositories to map standard models to vendor-specific device models, and publishing/iterating YANG models outside static RFCs (e.g., via living WG documents or GitHub workflows).

## 3. High-Level Consensus Takeaways (Section 3.4)

| Area                            | Consensus Takeaways                                                                                                                                                                                                                                                                                                         |
| :------------------------------ | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ecosystem (Sec 3.4.1)**       | Protocols, models, and tools still fail ease-of-use; tooling matters almost as much as protocols. Ecosystem remains fragmented (CLI, SNMP, NETCONF, RESTCONF, gNMI). Architecture/getting-started docs and open-source tools are lacking, though model-driven management succeeds where usable.                             |
| **Protocols (Sec 3.4.2)**       | NETCONF/YANG are rarely used for monitoring and lack full device coverage. Polling remains widespread while push-based streaming telemetry is desired but not yet ubiquitous.                                                                                                                                               |
| **Modeling (Sec 3.4.3)**        | Multi-vendor compatibility and exposure of vendor-specific knobs (not hiding differentiating features) are mandatory. Greater service-level modeling and verifiable configuration are required; off-box model translation adapters on management stations are a promising path.                                             |
| **Standardization (Sec 3.4.4)** | Rapid, predictable model development procedures (exploring models living outside RFCs) are needed. Reduce protocol/model complexity to agreed minimal core features; prioritize scalability across monitoring, configuration, and notifications; ground changes in operator use cases and vendor adoption ("running code"). |

## 4. Non-Consensus Items and Out-of-Scope Gaps (Sections 3.4.5, 4)

- **No Consensus Reached:** Whether NETCONF is broadly successful at large scale (many operators still rely on CLI/Expect) and whether NETCONF/RESTCONF and standard data models can ever be ubiquitous and keep pace with device feature velocity.
- **Not Covered in Depth:** Funding/maintenance strategies for open-source tooling, non-YANG/NETCONF management stacks, and greenfield AI/intelligent network management architectures.

## 5. Security and IANA Considerations (Sections 5-6)

- **Security Considerations:** As a workshop report, RFC 9968 does not directly impact Internet security.
- **IANA Considerations:** No IANA actions.

## 6. Design Implications Checklist

- [ ] Preserve **Composable, Declarative, Reproducible, Verifiable** semantics in network/service configuration models.
- [ ] Avoid hiding vendor-specific device knobs; support off-box translation adapters or explicit YANG deviations.
- [ ] Pair protocol/data-model specifications with open-source client tooling, example flows, and "running code" interoperability verification.
- [ ] Account for heterogeneous telemetry correlation (YANG-Push, BMP, IPFIX, Prometheus/SNMP) in observability pipelines.
