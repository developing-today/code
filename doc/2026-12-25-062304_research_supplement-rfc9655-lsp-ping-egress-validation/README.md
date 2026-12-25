# Research Supplement: IETF RFC 9655 - Egress Validation in LSP Ping and Traceroute Mechanisms

- **Track / Cells**: Track H (`H880-H882`)
- **Batch**: `21513-b666` (`offset-producer-seat`)
- **Primary Source**: IETF RFC 9655, _Egress Validation in Label Switched Path Ping and Traceroute Mechanisms_ (November 2024, Standards Track), https://www.rfc-editor.org/info/rfc9655/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9655 extends MPLS Label Switched Path (LSP) ping and traceroute (RFC 8029, RFC 8287) by defining an `Egress TLV` extension for use with the Nil Forwarding Equivalence Class (Nil FEC). When an entire label stack (such as an SR-MPLS policy path) is represented solely using Nil FECs to simplify intermediate hops, standard LSP ping cannot verify that the probe actually reached the intended egress node. The Egress TLV carries the expected egress IPv4 (4-octet) or IPv6 (16-octet) address so the terminating node can validate path termination while preserving backwards compatibility with transit nodes that do not recognize the TLV.

## 2. Core Protocol & Diagnostic Mechanisms

1. **Egress TLV Format**:
   - Attached alongside the Nil FEC in an MPLS echo request, carrying either a 4-octet IPv4 address or a 16-octet IPv6 address corresponding to the last label in the stack or the SR Policy Endpoint.
   - `Length` excludes the Type and Length header fields, enabling unambiguous IPv4 vs. IPv6 dispatch.
2. **Graceful Degradation & Backwards Compatibility**:
   - If a transit node does not support the extension, it reports standard transit switching with `Best-return-code` set to `8` ("Label switched at stack-depth `<RSC>`") and `Best-rtn-subcode` set to the label stack depth.
   - If an egress node does not recognize the Egress TLV and silently steps over it, egress validation is skipped and the probe falls back to baseline Nil FEC echo behavior rather than breaking liveness probes.
3. **Security Alignment**:
   - Conforms to RFC 8029 and RFC 8287 MPLS OAM security boundaries without introducing new attack surfaces beyond authenticated/rate-limited echo processing.

## 3. Design Implications for `developing-today/code`

- **End-to-End Relay & Multi-Hop Probe Verification**: In multi-hop relay or mesh diagnostics (where intermediate relays forward opaque envelopes without inspecting inner semantics), health probes should carry an explicit expected-egress target identifier so a misrouted probe cannot falsely report success when terminated by the wrong hop.
- **Explicit Distinction Between Transit and Egress Return Codes**: Diagnostic protocols should separate "forwarded cleanly at hop depth N" from "verified at intended endpoint" so partial upgrades across a mixed-version fleet degrade predictably.
- **Minimal-Overhead Path Probing**: Encoding a single compact endpoint-identity TLV avoids forcing every intermediate relay to maintain full per-path control-plane state just to support end-to-end reachability verification.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9655/`), and claims match RFC 9655.
