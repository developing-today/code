# Research Supplement: IETF RFC 9601 - Propagating Explicit Congestion Notification across IP Tunnel Headers Separated by a Shim

- **Batch / Track**: `21513-b655` / Track I (`I865-I867`)
- **Primary Source**: IETF RFC 9601, _Propagating Explicit Congestion Notification across IP Tunnel Headers Separated by a Shim_ (Proposed Standard, B. Briscoe, August 2024; updates RFC 6040 and GRE RFC 2784 among other encapsulation specs; companion to BCP 89 / RFC 9599)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9601/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

RFC 6040 standardized Explicit Congestion Notification (ECN) propagation between inner and outer IP headers for direct IP-in-IP tunnels, but many widely deployed tunneling protocols (such as GRE, RFC 2784) insert one or more shim headers -- or even an intermediate Layer 2 header -- between the outer and inner IP headers. RFC 9601 updates those IETF-controlled encapsulation specifications to comply with RFC 6040 and updates RFC 6040 itself with explicit safety rules for configuring legacy tunnel ingresses.

## 2. Normative Specification Summary

### 2.1 Tightly Coupled Shim Headers and Layering Boundaries

- A **tightly coupled shim header** is added or removed together with the outer IP header as part of the same encapsulation/decapsulation procedure (because the shim alone is insufficient for forwarding without the outer IP header). In these cases, propagating the 2-bit ECN field between inner and outer IP headers is generally feasible.
- When a tunnel adds an outer IP header plus a tightly coupled shim over a non-IP encapsulating header (such as an inner Ethernet header that may itself carry IP), inspecting inside the L2 frame is strictly a layering violation and cannot be required. However, where tunnel endpoints already inspect the inner IP header (for example, to map Diffserv codepoints per RFC 2983), independently propagating ECN is a benign optimization when following RFC 9599 Section 5.
- ECN propagation across shim-separated tunnels remains optional to implement and deploy because legacy non-ECN tunnel endpoints exist, some networks have no tunnel bottleneck, and deep L2 inspection may incur unacceptable overhead.

### 2.2 Mandatory Safety Rules for Tunnel Ingress Implementations

- To ensure operators can configure legacy or non-ECN-propagating tunnel ingresses safely without corrupting congestion signals:
  1. A tunnel ingress **MUST NOT** treat the former IPv4 Type of Service (ToS) octet or IPv6 Traffic Class octet as a single 8-bit field when copying headers, because coupling the 6-bit Diffserv field (RFC 2474 / RFC 3260) with the 2-bit ECN field violates Diffserv/ECN independence.
  2. A tunnel ingress **SHOULD** provide configuration support to zero the 2-bit ECN field (`Not-ECT`, `00`) of the outer IP header (preventing routers inside the tunnel from marking outer ECN bits that a legacy egress would silently discard upon decapsulation).

## 3. Architectural Relevance to `developing-today/code`

1. **Strict Bitfield Separation (DSCP vs. ECN)**: Never copy the IPv4 ToS or IPv6 Traffic Class byte wholesale across overlay/mesh tunnels; always mask and handle the 6-bit DSCP and 2-bit ECN fields independently.
2. **Safe Legacy Interop Default**: Zeroing outer ECN (`Not-ECT`) when egress ECN decapsulation is unverified prevents congestion-signal blackholes where bottleneck routers mark ECN instead of dropping packets, causing unresponsive flows.
3. **Clean Overlay Engineering**: Distinguishing tightly coupled shims (GRE, UDP/GENEVE, WireGuard-style overlays) from arbitrary L2 encapsulation clarifies when ECN propagation is safe and worthwhile.

## 4. Verification Checklist for Downstream Implementers

- Verify tunnel ingress header-copy code masks the 6-bit DSCP field (`0xfc`) separately from the 2-bit ECN field (`0x03`) rather than copying the full 8-bit byte.
- Confirm operators can configure outer ECN zeroing (`Not-ECT`) when interoperating with legacy or non-RFC-6040 egress endpoints.
- Confirm egress decapsulation merges outer CE marks into inner ECN per RFC 6040 when ECN propagation is enabled.
