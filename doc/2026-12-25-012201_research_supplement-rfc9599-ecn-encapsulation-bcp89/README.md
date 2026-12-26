# Research Supplement: RFC 9599 (BCP 89) -- ECN Encapsulation Guidelines

- Batch: 21513-b656 (offset-producer-seat)
- Track / Matrix Cells: Track A (A868-A870)
- Workstream: Refs #21513, Refs #18437, Refs #20785
- Primary Source: IETF RFC 9599 (BCP 89), "Guidelines for Adding Congestion Notification to Protocols that Encapsulate IP" (B. Briscoe, J. Kaippallimalil, August 2024) -- https://www.rfc-editor.org/info/rfc9599/

## 1. Executive Summary

RFC 9599 (BCP 89) establishes Best Current Practice design rules for adding Explicit Congestion Notification (ECN) propagation to lower-layer and tunneling protocols that encapsulate IP packets. It replaces the single paragraph of subnetwork ECN guidance in Section 13 of RFC 3819 with a comprehensive architectural model covering feed-forward-and-up, feed-up-and-forward, and feed-backward congestion signaling modes, alongside concrete requirements for shim-separated IP tunnels (paired with Standards Track companion RFC 9601).

## 2. Propagation Architectures & Wire-Design Principles

1. **Feed-Forward-and-Up Mode (RFC 6040 / RFC 5129 Pattern)**:
   - Lower-layer switches mark congestion on the encapsulating header and forward the packet to the subnet or tunnel egress, where decapsulation folds the outer congestion mark into the inner IP ECN field.
   - Where backwards compatibility with legacy ECN-unaware egress nodes is required, RFC 9599 recommends encoding congestion markings such that a legacy egress treats an unintelligible congested PDU as corrupt or invalid and drops it, preserving congestion feedback as packet loss rather than silently discarding the congestion signal.
2. **Feed-Up-and-Forward Mode**:
   - A lower-layer switch feeds congestion notification directly upward into the higher-layer IP ECN field without waiting for subnet egress.
   - Because inspecting inside an encapsulating header is a layering violation, Section 5 of RFC 9599 defines the strict conditions under which such an optimization remains benign.
3. **Feed-Backward Mode**:
   - Congested lower-layer nodes signal congestion backward toward the subnet ingress, which can pace traffic or translate the signal into IP-layer feedback.
4. **IP-in-IP Tunnels with Shim Headers & Null Mode**:
   - When an inner IP header is separated from an outer IP header by a shim header (for example, Geneve RFC 8926, GUE, CAPWAP RFC 5415, LISP RFC 9300, GRE RFC 2784, VXLAN RFC 7348, L2TPv2/v3, GTP), RFC 6040 propagation applies whenever feasible.
   - When a tunnel intentionally operates without ECN support (such as null mode, excessive header depth, or legacy implementations), the tunnel ingress MUST NOT copy inner ECN codepoints to the outer IP header; instead, operators configure the ingress to zero the outer IP ECN field (aligned with RFC 9601 Section 4) so transit routers drop rather than mis-mark packets.

## 3. Operational & Security Invariants

- **Consistent Congestion Monitoring Baseline**: Using the standard ECN propagation baseline lets network monitoring systems interpret outer-header congestion marks uniformly without per-tunnel heuristic detection.
- **No Silent Congestion Suppression**: Legacy egress behavior must never strip a congestion mark without either forwarding CE into the inner IP header or dropping the packet.
- **Security Considerations**: Inherits RFC 6040 threat models regarding spoofed or suppressed ECN codepoints across administrative tunnel boundaries.

## 4. Application to developing-today/code

- Guides overlay, relay, and encapsulated transport designs in `developing-today/code` (e.g., UDP/shim-encapsulated sync relays and multi-hop mesh overlays): explicitly choose full RFC 6040 propagation or strict null-mode outer-ECN zeroing, and never copy inner ECN bits onto an outer header when the egress cannot reconcile them.
