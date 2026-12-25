# Research Supplement: RFC 9634 -- DetNet OAM with the IP Data Plane

- **Batch**: `21513-b662` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H874-H876`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: IETF RFC 9634, *Operations, Administration, and Maintenance (OAM) for Deterministic Networking (DetNet) with the IP Data Plane* (Informational, October 2024) -- https://www.rfc-editor.org/info/rfc9634/
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`); awaiting integrator review and source-link verification.

## 1. Scope and Specification Summary

RFC 9634 (authored by G. Mirsky, M. Chen, and D. Black in the IETF DETNET Working Group) examines how existing IP Operations, Administration, and Maintenance (OAM) protocols and mechanisms apply to Deterministic Networking (DetNet, RFC 8655) domains that use the IP data plane, measured against the DetNet OAM functional requirements in RFC 9551.

Core technical dimensions covered by RFC 9634:

- **Proactive vs. on-demand OAM**: Distinguishes proactive monitoring (such as continuous failure detection) from on-demand operations (such as defect localization), combining active and hybrid OAM methods as categorized in RFC 7799.
- **Mapping active OAM to IP DetNet flows (Section 3.1)**: Analyzes how test packets must share fate with bounded-latency IP DetNet data flows across DetNet edge nodes and intermediate nodes performing Packet Replication, Elimination, and Ordering Functions (PREOF).
- **Encapsulation approaches (Sections 3.2-3.4)**: Evaluates active OAM carried via IP-in-UDP encapsulation (Section 3.2), DetNet-in-UDP encapsulation (Section 3.3), and Y.1731/G.8013 OAM frames using GRE-in-UDP encapsulation (Section 3.4) over IP or MPLS underlay networks.
- **Gap analysis**: Compares current IP OAM tools against RFC 9551 requirements to identify gaps where fate-sharing, path validation, or PREOF visibility require extensions.

## 2. Architectural Relevance to `developing-today/code` (`pkgs/id`)

For `pkgs/id` transport health probes, relay path verification, and deterministic sync observability:

1. **Fate-sharing probe design**: Active liveness and latency probes in `id-sync` or relay fabrics should traverse the same UDP/IP 5-tuple and encapsulation path as live sync traffic so defect localization reflects actual data-plane health.
2. **Separation of proactive and on-demand checks**: Keep lightweight proactive failure detection distinct from heavier on-demand path diagnostics to avoid distorting bounded-latency budgets.
3. **Underlay independence**: Structuring OAM envelopes cleanly over UDP mirrors RFC 9634's encapsulation patterns when operating across heterogeneous WAN/LAN underlays.

## 3. Verification and Follow-Up Checklist

- Confirm https://www.rfc-editor.org/info/rfc9634/ resolves and matches the October 2024 DETNET WG RFC.
- Ensure no forbidden auto-closing issue tokens appear in commit messages or prose.
- Track alignment between `id-sync` transport probes and fate-sharing OAM principles under `#21513`.
