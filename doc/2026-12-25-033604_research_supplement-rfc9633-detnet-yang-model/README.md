# Research Supplement: RFC 9633 -- Deterministic Networking (DetNet) YANG Data Model

- **Batch**: `21513-b661` (`code-producer-seat`)
- **Track / Cells**: Track F (`F874-F876`)
- **Primary Source**: IETF RFC 9633, *Deterministic Networking (DetNet) YANG Data Model* (X. Geng, Y. Ryoo, D. Fedyk, R. Rahman, Z. Li, Standards Track, October 2024) -- https://www.rfc-editor.org/info/rfc9633/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9633 defines a Network Management Datastore Architecture (NMDA)-compliant YANG data model for controller-based provisioning and operational status reporting of Deterministic Networking (DetNet) flows. It enables end-to-end bounded latency and zero congestion loss across edge, relay, and transit nodes without requiring an in-band signaling protocol.

## 2. Core Data Model Structure

1. **Three-Layer Architecture & Shared Traffic Profiles**:
   - Models DetNet across three distinct layers: the **App-flow data layer**, the **service sub-layer** (flow identification, tunnel init/termination, service protection functions), and the **forwarding sub-layer** (underlying IP next-hop or MPLS label forwarding).
   - Shared **traffic profiles** capture traffic specification parameters and can be referenced by any layer, with member back-references tracking which flows share a profile.
   - Each layer distinguishes ingress operations (switching, aggregation, encapsulation) from egress operations (switching, disaggregation, decapsulation), with unidirectional configuration supported.
2. **Scalable Flow Aggregation**:
   - Supports mapping individual DetNet flows into aggregated flows (relay nodes aggregating forwarding sub-layers into a service sub-layer; transit nodes aggregating forwarding sub-layers into a forwarding sub-layer) with adjusted aggregated traffic specifications.

## 3. Relevance to `developing-today/code`

- **Declarative QoS & Flow Aggregation Schemas**: Separating application flows, service protection policies, and shared traffic profiles in a controller-driven schema provides a clean pattern for declarative scheduling and bandwidth-budget configuration across `fleet` nodes.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9633/ (DOI: https://doi.org/10.17487/RFC9633)
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
