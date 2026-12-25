# Research Supplement: RFC 9673 - IPv6 Hop-by-Hop Options Processing Procedures

- **Batch / Track**: 21513-b669 / Track B (B886-B888)
- **Primary Source**: IETF RFC 9673, _IPv6 Hop-by-Hop Options Processing Procedures_, Proposed Standard, October 2024 (Updates RFC 8200)
- **Authors / Area**: R. Hinden, G. Fairhurst, 6MAN Working Group / Internet Area
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9673/ (DOI: 10.17487/RFC9673)
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9673 updates IPv6 (RFC 8200) to make Hop-by-Hop Options (`Next Header = 0`) viable on modern high-speed networks. Historically, routers punted packets carrying Hop-by-Hop headers to the Control Plane (Slow Path) or dropped them outright to protect forwarding performance. RFC 9673 establishes that routers must not drop packets solely because they contain a Hop-by-Hop Options header, should process only options executable at Full Forwarding Rate (Fast Path), and should skip unrecognized or unconfigured options rather than triggering mandatory drops.

## 2. Forwarding & Processing Procedures

### 2.1 Fast Path vs. Slow Path Separation

- **No Blanket Drops**: A router MUST NOT drop a packet solely because it carries a Hop-by-Hop Options header.
- **Full Forwarding Rate (Fast Path)**: Routers SHOULD process only those Hop-by-Hop options they are explicitly configured to handle at Full Forwarding Rate without degrading aggregate packet forwarding or punting transit traffic to the Control Plane (Slow Path).
- **Skipping Unrecognized Options**: Unrecognized or unconfigured options SHOULD be skipped. For legacy option action bits `01`, `10`, and `11`, RFC 9673 relaxes mandatory discard and ICMPv6 Parameter Problem (Code 2) generation to optional (`MAY`) when explicitly configured.

### 2.2 Router Alert Exception & DoS Protection

- **Sole Control Plane Exception**: The IPv6 Router Alert option (RFC 2711) remains the single sanctioned exception that may invoke Control Plane processing.
- **Mandatory Protections**: Routers processing Router Alert MUST apply strict ACLs, rate limiting, and protocol-of-interest filtering (RFC 6398) so transit packets cannot exhaust Control Plane CPU.

### 2.3 Source & New Option Design Guidance

- **Header Ordering & Budget**: Sources should place the most important Hop-by-Hop options first and keep the total Extension Header chain compact (under 40 bytes where possible) to stay within hardware parsing windows.
- **Skip-Safe Action Bits**: New Hop-by-Hop options should default to action bits `"00"` (skip if unrecognized) so intermediate routers without support forward packets cleanly.
- **Incremental Path Probing ("Racing")**: Senders should probe end-to-end path traversal using lightweight test packets without user data ("racing" against baseline probes) before enabling Hop-by-Hop telemetry or signaling on live application flows.

## 3. Architectural Applicability to developing-today/code

- **Fast-Path / Control-Plane Isolation**: Separating O(1) inline packet/request metadata handling from slow-path control logic prevents crafted metadata headers from causing tail-latency spikes or DoS in gateways and proxies.
- **Skip-Safe Extensibility**: Defaulting new optional telemetry headers to skip-on-unrecognized (`00` semantics) guarantees graceful forward compatibility across heterogeneous fleet versions.
- **Active Path Probing**: Racing empty capability probes before attaching optional extension metadata avoids black-holing production streams behind middleboxes.

## 4. Verification & Handoff Notes

- Strictly additive documentation supplement; no runtime code, Cargo manifests, or build files modified.
- `compiled_by_producer: false`; integrator should verify clean `git am --3way` application and markdown hygiene.
