# Research Supplement: RFC 9631 -- The IPv6 Compact Routing Header (CRH)

- **Batch**: `21513-b661` (`code-producer-seat`)
- **Track / Cells**: Track E (`E874-E876`)
- **Primary Source**: IETF RFC 9631, _The IPv6 Compact Routing Header (CRH)_ (Experimental, August 2024) -- https://www.rfc-editor.org/info/rfc9631/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9631 defines two Experimental IPv6 Routing Header types -- **CRH-16** and **CRH-32** -- that allow IPv6 source nodes to specify loose or strict forwarding paths using compact 16-bit or 32-bit Segment Identifiers (CRH SIDs) instead of full 128-bit IPv6 addresses. Each CRH SID indexes an entry in the local router's CRH Forwarding Information Base (CRH-FIB), significantly reducing header overhead for source-routed paths.

## 2. Core Protocol Mechanics & Security Model

1. **Reverse-Ordered Compact SIDs & CRH-FIB Lookup**:
   - CRH SIDs are encoded in reverse path order (the first SID represents the final interface in the path) and may carry either domain-wide or node-local significance because each SID is processed only by the router whose address matches the packet's Destination Address.
   - Textual representation for 16-bit SIDs uses lowercase hexadecimal with leading zeros omitted (and a single `0` for the all-zeros SID).
2. **Trust Domain & Mandatory ACL Enforcement**:
   - Trust is restricted to nodes operated by the same administrative party (typically identified via operator IP prefixes).
   - Nodes must deploy ACLs discarding CRH packets whenever the Source Address does not belong to a trusted node and the Destination Address identifies an interface on the local node.
   - Compatible with end-to-end IPv6 Authentication Header (AH, RFC 4302) because the source calculates the ICV over the packet as it arrives at the destination.

## 3. Relevance to `developing-today/code`

- **Compact Relay Path Encoding**: Indexing multi-hop relay waypoints via short local or domain-scoped identifiers with strict ingress trust-boundary ACLs offers a low-overhead design pattern for overlay path steering in `fleet` and homelab mesh networks.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9631/
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
