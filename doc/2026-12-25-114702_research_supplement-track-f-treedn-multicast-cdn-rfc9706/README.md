# Track F Research Supplement: TreeDN Tree-Based Multicast CDN (RFC 9706)

- **Batch**: `21513-b677`
- **Track & Items**: Track F (`F895-F897`)
- **Primary Source**: [RFC 9706: TreeDN: Tree-Based Content Delivery Network (CDN) for Live Streaming to Mass Audiences](https://www.rfc-editor.org/info/rfc9706/)
- **DOI**: `https://doi.org/10.17487/RFC9706`
- **Metadata**: January 2025, Informational, MOPS Working Group (OPS Area), Authors: L. Giuliano, C. Lenart, R. Adam
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Executive Summary

RFC 9706 describes TreeDN, an architectural model for delivering live mass-audience streams (and large synchronous file distributions such as OS updates) by combining native Source-Specific Multicast (SSM) inside multicast-capable networks with unicast-encapsulated network overlays (such as Automatic Multicast Tunneling, AMT) for off-net receivers. TreeDN enables service providers to offer Replication-as-a-Service (RaaS) directly on existing routing infrastructure without deploying dedicated CDN edge storage clusters, while eliminating marginal per-viewer bandwidth costs at the content source.

## 2. Live Streaming Pressures and Multicast Blockers (Sections 3-5)

- **Mass-Audience Live Constraints**: Live sports, broadcast events, and 4K/8K/AR streams operate with tight playout buffers (often under 7 seconds) and experience step-function join surges that strain unicast CDN edge capacity and cache hierarchies.
- **Overcoming Three Historical Multicast Blockers**:
  1. **"All or Nothing"**: Overlay tunneling (AMT, RFC 7450, or LISP, RFC 9300) bridges unicast-only access networks to multicast-enabled backbones so receivers do not require end-to-end native multicast.
  2. **"It's Too Complex"**: Restricts deployments to Source-Specific Multicast (SSM, RFC 4607), deprecating Any-Source Multicast (ASM) per RFC 8815 and eliminating Rendezvous Points (RPs), MSDP, and shared-tree complexity.
  3. **"Chicken and Egg"**: Content sources can reach global unicast audiences immediately through AMT Relays while transparently benefiting from native multicast wherever access ISPs enable it.

## 3. Core TreeDN Architecture (Sections 6-8)

- **On-Net Native Replication**: Supports standard SSM underlay protocols -- PIM-SSM (RFC 7761), mLDP (RFC 6388), Global Table Multicast (GTM, RFC 7716), BGP-MVPN (RFC 6513), BIER (RFC 8279), or SR P2MP (RFC 9524) -- with host joins via IGMPv3 (RFC 3376) and MLDv2 (RFC 3810).
- **Off-Net Overlay Delivery**: Receivers on unicast-only networks run an AMT Gateway (embedded in the player, OS, or CPE) that discovers and tunnels to an AMT Relay (RFC 7450) at the edge of the multicast-enabled network, with optimal relay discovery guided by RFC 8777.
- **Replication-as-a-Service (RaaS) & Source Democratization**: Service providers monetize existing router replication fabric rather than power-hungry edge caches, and independent publishers can stream to millions at constant source egress cost.

## 4. Transport, Reliability, Operations, and Deployments (Sections 9-12)

- **Hybrid Unicast Control Plane**: Bidirectional functions -- personalized ad insertion, playback telemetry, DRM/key distribution (e.g., GKM-IKEv2), and adaptive bitrate (ABR) manifest switching -- remain over out-of-band unicast.
- **Loss Recovery and Congestion Control**: Combines Forward Error Correction (FEC, demonstrated in EUMETSAT handling up to 5% packet loss and 400 ms interruptions), NORM (RFC 5740), and multi-channel ABR (RFC 8085 Section 4.1, DVB-MABR, MAUD), with UDP/AMT congestion control governed by RFC 7450 Section 4.1.4.2 and RFC 8085.
- **Operational Visibility & Security**: Operators gain native multicast forwarding-cache telemetry and Reverse Path Forwarding (RPF) path control. Security inherits SSM's source-filtering advantages (RFC 4609, RFC 8815) alongside AMT/UDP/IGMP/MLD hardening considerations (RFC 7450 Section 6).
- **Real-World Deployments**: EUMETCast Terrestrial over GEANT, the Multicast Menu (`menu.treedn.net`), and the RARE BIER+AMT testbed.

## 5. Engineering Relevance for `developing-today/code`

- **Hybrid Live Delivery Topologies (`F895`)**: Validates combining multicast/tree replication for bulk live media with unicast side-channels for authentication, telemetry, and ABR control.
- **Incremental Overlay Adoption (`F896`)**: AMT Gateway-to-Relay encapsulation offers a clean fallback architecture when edge networks lack native multicast support.
- **Resilience Budgets (`F897`)**: Documented FEC recovery thresholds (5% loss / 400 ms outage) and <7-second playout constraints provide concrete engineering targets for live streaming pipelines.
