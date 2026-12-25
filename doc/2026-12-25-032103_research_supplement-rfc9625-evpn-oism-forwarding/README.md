# Research Supplement: RFC 9625 -- EVPN Optimized Inter-Subnet Multicast (OISM) Forwarding

- **Batch**: `21513-b660` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A874-A876`)
- **Primary Source**: IETF RFC 9625, *EVPN Optimized Inter-Subnet Multicast (OISM) Forwarding* (Standards Track, August 2024) -- https://www.rfc-editor.org/info/rfc9625/
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9625 defines Optimized Inter-Subnet Multicast (OISM) forwarding procedures for Ethernet VPNs (EVPNs), enabling optimal L2/L3 routing of IP multicast traffic across different Broadcast Domains (BDs) within the same Tenant Domain without tromboning traffic out of and back into the same router. It also supports IP multicast flows originating from or destined to networks external to the EVPN domain.

## 2. Core Forwarding Architecture

1. **Supplemental Broadcast Domain (SBD) and IRB Interfaces**:
   - Within a Tenant Domain, each PE maintains an Integrated Routing and Bridging (IRB) interface connecting its L3 routing instance to each attached BD, plus a dedicated IRB interface connecting L3 routing to the Supplemental Broadcast Domain (SBD).
   - SMET routes are distributed across PEs attached to the Tenant Domain so upstream PEs learn which downstream PEs have interested receivers.
2. **Single-Hop Inter-PE Replication + Local L3 Routing**:
   - When an `(S,G)` multicast frame arrives on an Attachment Circuit (AC) in BD1, the ingress PE forwards the frame unchanged across the backbone (using IR, AR, BIER, or P2MP tunnels) directly to interested EVPN PEs without traversing IRB interfaces on the inter-PE leg.
   - Simultaneously, the PE sends the frame up BD1's IRB interface into its local L3 routing instance, which decapsulates the IP packet, decrements TTL, updates checksums, and re-encapsulates it down IRB interfaces to any other local BDs (e.g., BD2) that have local receivers for `(S,G)`.
   - If an egress PE is not attached to the source BD, it infers the apparent source BD as the SBD and routes locally to its attached receiver BDs.
3. **Elimination of Legacy Multicast Control-Plane Overhead**:
   - Removes the need for Rendezvous Points (RPs), shared trees, and upstream multicast hop selection inside the tenant domain while preserving EVPN multihoming split-horizon loop prevention.

## 3. Relevance to `developing-today/code`

- **Cross-Partition Event Distribution**: The SBD + local-fanout pattern provides a clean architectural template for routing multi-tenant or cross-namespace broadcasts in `fleet` and `id-sync` without duplicate backbone hops or centralized rendezvous bottlenecks.

## 4. Verification & Source Notes

- Primary specification: https://www.rfc-editor.org/info/rfc9625/
- Producer status: Strictly additive documentation supplement (`compiled_by_producer: false`); verification requires integrator review and link checking.
