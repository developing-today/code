# Track E Research Supplement: Refresh-Interval Independent RSVP FRR Facility Protection (RFC 9705)

- **Batch**: `21513-b677`
- **Track & Items**: Track E (`E895-E897`)
- **Primary Source**: [RFC 9705: Refresh-Interval Independent RSVP Fast Reroute Facility Protection](https://www.rfc-editor.org/info/rfc9705/)
- **DOI**: `https://doi.org/10.17487/RFC9705`
- **Metadata**: March 2025, Proposed Standard (updates RFC 4090), MPLS Working Group (RTG Area), Authors: C. Ramachandran, T. Saad, D. Pacella
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9705 updates RFC 4090 (MPLS-TE Fast Reroute) to eliminate implicit reliance on short RSVP state-refresh timeouts during facility backup protection. In large MPLS networks running Refresh-Interval Independent RSVP (RI-RSVP, RFC 8370) with reliable message delivery (RFC 2961), refresh intervals can be set to very long durations, causing legacy RFC 4090 teardown and merge-point procedures to leak stale LSP state. RFC 9705 introduces explicit PLR-to-MP signaling, a new `CONDITIONS` object for Conditional PathTear, and Remote PathTear procedures.

## 2. Core Problem and RI-RSVP Advertisement Gate (Sections 1, 3-4.1)

- **State Cleanup Conflict**: Classic RFC 4090 assumes that after a link or node failure, unrefreshed upstream or intermediate LSP state expires quickly via short refresh timeouts (typically 30 seconds). Under RI-RSVP (RFC 8370), refresh intervals are decoupled from state-liveness detection, so stale state would persist indefinitely without explicit signaling.
- **Normative Prerequisite**: Any node supporting RFC 4090 facility backup protection MUST NOT advertise the RI-RSVP capability `I-bit` (RFC 8370) unless it implements all RFC 9705 extensions.

## 3. Protocol Mechanisms (Sections 4.2-4.5)

1. **PLR-to-MP Handshake & Remote Path State (Section 4.2)**:
   - Reuses the `B-SFRR-Ready` Extended ASSOCIATION object (RFC 8796) alongside remote Node-ID Hello sessions (RFC 4558, using `TTL=255` for non-immediate neighbors).
   - Enables Point of Local Repair (PLR) and Merge Point (MP) nodes to discover Link-Protecting MP (LP-MP) and Node-Protecting MP (NP-MP) roles and instantiate `"remote"` path state on the MP before local repair occurs.
2. **Conditional PathTear and `CONDITIONS` Object (Section 4.3)**:
   - Defines a new optional **CONDITIONS** object (`Class=135`, in the `10bbbbbb` ignore-if-unknown class-number space, `C-type=1`, 32-bit Flags field with bit 31 = `0x0001` Merge-point `M` bit).
   - When an upstream node or failed transit router sends a Conditional PathTear (`M=1`), non-MP nodes delete their local Path/Resv state and propagate a normal PathTear.
   - An NP-MP receiving the Conditional PathTear retains its protected LSP state and strips the failed PHOP's `B-SFRR-Ready` object before forwarding downstream, preventing unintended teardown of locally repaired traffic.
3. **Remote PathTear (Section 4.4)**:
   - Sent by the PLR directly to the MP's Node-ID IP address with `TTL=255` when explicit state deletion is required during or after local repair: management-initiated teardown during local repair, local repair failure, or a Resv RRO change that removes a former NP-MP from the protected path.
4. **Preemption During Local Repair (Section 4.5)**:
   - If a locally repaired LSP is preempted, the node sends a normal PathTear and deletes both Path State Block (PSB) and Resv State Block (RSB) state cleanly.

## 4. Incremental Deployment and Security Considerations (Sections 4.6-5)

- **Backward Compatibility Fallback**: If any adjacent or next-next neighbor (NHOP, NNHOP, PHOP, or PPHOP) does not advertise RI-RSVP-FRR support, the node falls back to default 30-second refresh intervals for affected sessions and suppresses Conditional and Remote PathTear messages, allowing phased regional rollouts.
- **Security Hardening**: Because remote Node-ID Hellos and Remote PathTears traverse multiple hops (`TTL=255`), RFC 9705 recommends cryptographic authentication using HMAC-SHA256, HMAC-SHA384, or HMAC-SHA512 (RFC 2747), per-neighbor or global Node-ID authentication keys, and strict session-count resource limits against spoofed remote session exhaustion.

## 5. Engineering Relevance for `developing-today/code`

- **Control-Plane State Machine Design (`E895`)**: Demonstrates how decoupling refresh timers from failure detection requires explicit conditional-delete semantics (`CONDITIONS` `M` bit) to prevent race conditions between failover and teardown.
- **Capability-Gated Rollouts (`E896`)**: The strict `I-bit` gate plus per-neighbor 30-second fallback illustrates safe mixed-version protocol negotiation across heterogeneous topologies.
- **Multi-Hop Control-Plane Authentication (`E897`)**: Highlights the security boundary shift when control messages move from `TTL=1` link-local framing to `TTL=255` Node-ID targeting.
