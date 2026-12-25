# Research Supplement: RFC 9617 -- YANG Data Model for IOAM

- Batch: 21513-b658 (offset-producer-seat)
- Track / Matrix Cells: Track C (C871-C873)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9617 (Proposed Standard), "A YANG Data Model for In Situ Operations, Administration, and Maintenance (IOAM)" (T. Zhou, Ed., J. Guichard, F. Brockners, S. Raghavan, August 2024) -- https://www.rfc-editor.org/info/rfc9617/

## 1. Executive Summary

RFC 9617 specifies a YANG 1.1 (RFC 7950) configuration data model for In Situ Operations, Administration, and Maintenance (IOAM), standardizing declarative control over on-path hybrid telemetry collection and export (both in-band and out-of-band) across the data fields defined in RFC 9197 and RFC 9326.

## 2. Five Modeled IOAM Telemetry Options

1. **Incremental Trace-Option (RFC 9197)**:
   - Each transit node appends its telemetry data dynamically as packets traverse the path, minimizing fixed header overhead on short paths.
2. **Pre-allocated Trace-Option (RFC 9197)**:
   - The encapsulating node reserves fixed space upfront for all expected transit hops, simplifying transit-node write paths at the cost of larger initial packet size.
3. **Direct Export (DEX) Option (RFC 9326)**:
   - Instructs transit nodes to export telemetry records out-of-band directly to a collector rather than accumulating per-hop data inside the data packet.
4. **Proof of Transit (POT) Option (RFC 9197)**:
   - Carries cryptographic path-verification data proving a packet traversed a required sequence of service nodes.
5. **Edge-to-Edge (E2E) Option (RFC 9197)**:
   - Carries data written at ingress and consumed only at egress (such as sequence numbers and end-to-end timestamps) without transit modification.

## 3. Application to developing-today/code

- Provides a clean taxonomy for configurable observability modes in `developing-today/code` distributed pipelines: expose declarative switches separating lightweight edge-to-edge tracing, out-of-band direct export (avoiding payload bloat), and per-hop trace capture for debugging multi-relay sync hops.
