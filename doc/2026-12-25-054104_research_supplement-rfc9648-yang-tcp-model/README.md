# Research Supplement: IETF RFC 9648 - YANG Data Model for TCP

- **Track / Cells**: Track D (`D880-D882`)
- **Batch**: `21513-b665` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9648, *YANG Data Model for TCP* (October 2024, Standards Track), https://www.rfc-editor.org/info/rfc9648/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9648 defines the `ietf-tcp` YANG 1.1 module (`urn:ietf:params:xml:ns:yang:ietf-tcp`, prefix `tcp`) for configuring and monitoring TCP stacks and connections, building directly on the reusable client/server groupings in RFC 9643. It formalizes how TCP parameters stratify across four distinct operational scopes -- system-wide, interface-level, per-connection, and application-preference templates -- and documents concrete security boundaries for authentication nodes, connection tables, and statistics reset actions.

## 2. Core Protocol & Model Mechanisms

1. **Four-Tier Configuration Scope Taxonomy**:
   - **System-wide configuration**: Stack-global feature toggles such as TCP window scaling (RFC 9293).
   - **Interface configuration**: Per-interface settings such as Maximum Segment Size (MSS) and hardware offloading parameters.
   - **Connection parameters**: Per-socket behavioral overrides such as disabling Nagle's algorithm (`TCP_NODELAY`), often composed into higher-layer protocol models (e.g., BGP-4).
   - **Application preferences**: Reusable transport templates and profiles (aligned with TAPS transport-service abstractions).
2. **Composable Grouping Reuse**:
   - Imports `ietf-tcp-client` and `ietf-tcp-server` groupings from RFC 9643 so `ietf-tcp` can operate either standalone or embedded inside protocol-specific configuration stacks.
3. **Sensitivity & Access-Control Boundaries**:
   - **Authentication configuration**: Unauthorized modification can disable TCP authentication and disrupt or hijack protected sessions.
   - **Connection tables & statistics**: Unrestricted read access leaks active peer topology and stack metrics useful for targeted attacks.
   - **Statistics `reset` action**: Clearing TCP counters is a privileged operation that must be gated to prevent audit/anomaly-detection blind spots.

## 3. Design Implications for `developing-today/code`

- **Explicit Scope Hierarchy for Network Tuning**: Transport configuration in `pkgs/id` and `fleet` should explicitly distinguish global defaults, interface overrides, per-connection socket options, and reusable app profiles so precedence is deterministic and auditable.
- **Least-Privilege Telemetry & Reset Gating**: Exposing live connection listings or transport counters requires read-tier authorization, and any counter-reset action must be separated from read-only diagnostics so operators or automated probes cannot erase forensic evidence.
- **Layered Transport Composition**: Composing base TCP client/server settings with stack-level monitoring avoids duplicating socket knobs across sync, relay, and RPC subsystems.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9648/`), and claims match RFC 9648.
