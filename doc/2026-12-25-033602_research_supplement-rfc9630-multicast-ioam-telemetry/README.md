# Research Supplement: RFC 9630 -- Multicast On-Path Telemetry Using IOAM

- **Batch**: `21513-b661` (`code-producer-seat`)
- **Track / Cells**: Track D (`D874-D876`)
- **Primary Source**: IETF RFC 9630, *Multicast On-Path Telemetry Using In Situ Operations, Administration, and Maintenance (IOAM)* (Standards Track, August 2024) -- https://www.rfc-editor.org/info/rfc9630/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9630 adapts In Situ Operations, Administration, and Maintenance (IOAM) trace and Direct Export (DEX) options for IP multicast forwarding trees. Naive in-packet trace accumulation on multicast branches causes redundant telemetry duplication across downstream leaves; RFC 9630 defines per-hop and per-section postcard mechanisms to reconstruct the multicast tree, measure per-path delay and jitter, and pinpoint packet-drop locations without redundant data export.

## 2. Core Telemetry Mechanisms

1. **Multicast Telemetry Requirements**:
   - Reconstruct and visualize the active multicast tree directly from data-plane observations.
   - Measure per-branch packet delay and jitter performance.
   - Localize multicast packet-drop sites and failure reasons.
2. **Per-Hop Postcard (IOAM DEX) & Per-Section Postcard (IOAM Trace)**:
   - Supports correlation of exported telemetry records across branching nodes without carrying duplicated upstream trace stacks down every leaf.
   - Applies to multicast deployments including Mtrace Version 2, PIM, and MVPN PMSI Tunnel Attributes.
3. **Export Rate & Blast-Radius Controls**:
   - Security considerations recommend packet sampling, export rate limiting, and restricting IOAM processing/export to a configured subset of nodes (such as branching nodes only) to prevent telemetry amplification.

## 3. Relevance to `developing-today/code`

- **Fanout & Relay Tree Observability**: Per-branch postcard telemetry with branching-node scoping maps directly to tracing multi-hop `id-sync` fanout trees without bloating replicated payloads or overwhelming telemetry collectors.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9630/
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
