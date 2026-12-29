# Research Supplement: IETF RFC 9667 - Dynamic Flooding on Dense Graphs

- **Track / Cells**: Track C (`C883-C885`)
- **Batch**: `21513-b667` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9667, _Dynamic Flooding on Dense Graphs_ (October 2024, Experimental), https://www.rfc-editor.org/info/rfc9667/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9667 defines an experimental protocol extension for IS-IS and OSPF (OSPFv2/OSPFv3) that reduces link-state flooding overhead on dense topologies (such as spine-leaf data-center fabrics) by restricting routine flooding to a dynamically computed, biconnected sparse subgraph ("flooding topology") rather than every physical link. It supports both centralized computation (by an elected Area Leader) and distributed computation, while preserving full interoperability with legacy nodes that do not support dynamic flooding.

## 2. Core Protocol & Topology Mechanisms

1. **Area Leader Election & Mode Selection**:
   - Nodes advertise an `Area Leader Sub-TLV` (priority `0-255`, algorithm selector) to elect a coordinator and select either centralized mode (Leader computes and distributes the flooding topology via Flooding Path TLVs) or distributed mode (all nodes run the same deterministic algorithm).
2. **Sparse Flooding Topology & Diameter Trade-offs**:
   - While an `O(N)` simple cycle provides minimal redundancy, its diameter grows to `N/2`, delaying convergence at scale; practical flooding topologies add bounded chords to keep propagation latency low while eliminating redundant `O(E)` duplicate updates.
   - Legacy nodes that do not support dynamic flooding are automatically included in the flooding topology so connectivity between dynamic-flooding islands is never partitioned.
3. **Diagnostic Observability (`LEEF`) & On-Demand Flooding Requests**:
   - Nodes may optionally advertise `Local Edges Enabled for Flooding (LEEF)` for operational debugging and can signal an adjacent node to temporarily enable flooding on a link via Link-Local Signaling (LLS) flags when recovering from link failures.

## 3. Design Implications for `developing-today/code`

- **Dense Gossip & Anti-Entropy Optimization**: In `id-sync` mesh/gossip overlays with high peer degree, maintaining a sparse biconnected spanning overlay (with bounded diameter) cuts duplicate message amplification while retaining single-link fault tolerance.
- **Graceful Mixed-Version Interoperability**: Treating non-upgraded peers as always-flood participants prevents silent partition bugs during rolling fleet upgrades.
- **Explicit Flooding-Edge Telemetry**: Exposing active gossip/flooding edges (analogous to `LEEF`) gives operators immediate visibility into propagation paths and diameter regressions without intrusive packet capture.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9667/`), and claims match RFC 9667.
