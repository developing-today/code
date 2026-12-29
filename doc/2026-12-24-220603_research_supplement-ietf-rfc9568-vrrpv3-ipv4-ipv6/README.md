# Research Supplement: IETF RFC 9568 - Virtual Router Redundancy Protocol (VRRP) Version 3 for IPv4 and IPv6

- **Primary Source**: A. Lindem and A. Dogra, "Virtual Router Redundancy Protocol (VRRP) Version 3 for IPv4 and IPv6", IETF RFC 9568, Proposed Standard, DOI 10.17487/RFC9568, April 2024 (<https://www.rfc-editor.org/info/rfc9568/>).
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Batch `21513-b650`, Track G `G859-G861`).

## Summary

RFC 9568 defines Version 3 of the Virtual Router Redundancy Protocol (VRRP) for both IPv4 and IPv6, obsoleting RFC 5798 (which in turn obsoleted RFC 3768 for VRRPv2 IPv4). VRRP provides automatic failover of a default gateway IP address among a group of routers sharing a virtual router identifier without requiring dynamic routing or router discovery on end hosts.

## Protocol Lineage and Key Properties

1. **Unified IPv4 and IPv6 Specification**: VRRPv3 consolidates redundancy election and advertisement mechanics for both IPv4 and IPv6 under a single Proposed Standard specification in the IETF Routing Area.
2. **Faster IPv6 Failover**: For IPv6 networks, VRRPv3 achieves substantially faster switchover to a Backup router than relying solely on standard IPv6 Neighbor Discovery (ND) reachability timeouts.
3. **Active/Backup Election Model**: Routers configured for a shared virtual router group elect an Active router based on configured priority (with IP address owner precedence) and exchange periodic advertisements so Backup routers detect Active failure and assume forwarding responsibility.
4. **Operational Scope**: VRRP operates strictly at the first-hop LAN boundary; hosts continue forwarding packets to the virtual MAC/IP gateway seamlessly across router failover events.

## Architectural Relevance

For high-availability edge gateways, homelab/cluster ingress, and LAN relay failover designs in `developing-today/code`, RFC 9568 documents the canonical active/backup first-hop failover state machine and highlights why sub-second advertisement timers and deterministic priority tie-breaking matter for dual-stack IPv4/IPv6 deployments.
