# Research Supplement: IETF RFC 9663 - DHCPv6-PD Unique IPv6 Prefixes per Client

- **Track / Cells**: Track A (`A883-A885`)
- **Batch**: `21513-b667` (`code-producer-seat`)
- **Primary Source**: IETF RFC 9663, *Using DHCPv6 Prefix Delegation (DHCPv6-PD) to Allocate Unique IPv6 Prefixes per Client in Large Broadcast Networks* (October 2024, Best Current Practice / Informational), https://www.rfc-editor.org/info/rfc9663/
- **References**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9663 describes an IPv6 deployment architecture for large broadcast networks (enterprise Wi-Fi, campus, or multi-tenant LANs) where each connected client receives a dedicated IPv6 prefix via DHCPv6 Prefix Delegation (DHCPv6-PD, RFC 8415) rather than sharing a single on-link SLAAC prefix. By shifting multi-address allocation from the network's Neighbor Discovery (ND) tables onto the client's own delegated prefix, first-hop routers scale with the number of devices rather than the number of IPv6 addresses.

## 2. Core Architectural Benefits & Mechanisms

1. **O(Devices) Router State & Reduced Multicast**:
   - First-hop routers install a single route per device pointing to the client's link-local address instead of tracking every temporary or container IPv6 address in ND/SAVI/VXLAN tables.
   - Eliminates global-address Duplicate Address Detection (DAD) and cuts Neighbor Discovery multicast chatter across shared links.
2. **Reduced ND Attack Surface & Per-Device Policy**:
   - When all clients use delegated prefixes, operators can remove the shared on-link PIO (`A` flag), closing RFC 6583 ND cache-exhaustion vectors.
   - Dedicated prefixes enable stable per-device ACLs, deterministic IPv6-to-MAC forensics from DHCPv6-PD lease logs, and clean fate sharing (all of a client's global addresses route through one prefix).
3. **Transparent Downstream Extension**:
   - Delegating a prefix large enough for SLAAC allows a client host to number local VMs, containers, or downstream peers without IPv4-style NAT.

## 3. Design Implications for `developing-today/code`

- **Mesh & Local-Subnet Node Addressing**: For `fleet` clusters and local homelab/multi-container hosts running `id` nodes, assigning each node a dedicated prefix/namespace block simplifies peer routing tables and per-node firewall policy even when individual sandboxes or ephemeral workers rotate addresses.
- **Deterministic Fate Sharing**: Grouping all service endpoints on a node under a single routable prefix makes connectivity diagnostics and failover detection cleaner than independent per-address leases.
- **Safe Rollout Signaling**: As noted in follow-on work (RFC 9762), clients must not assume per-client PD is universally available on small-pool networks without explicit router/network capability signaling.

## 4. Verification & Contract Notes

- Strictly additive documentation supplement; no production code modified.
- Landing verification: confirm Markdown renders cleanly, all links resolve (`https://www.rfc-editor.org/info/rfc9663/`), and claims match RFC 9663.
