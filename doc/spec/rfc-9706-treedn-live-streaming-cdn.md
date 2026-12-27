# RFC 9706: TreeDN: Tree-Based Content Delivery Network (CDN) for Live Streaming to Mass Audiences

## Metadata

- **RFC**: [RFC 9706](https://www.rfc-editor.org/info/rfc9706/)
- **Title**: TreeDN: Tree-Based Content Delivery Network (CDN) for Live Streaming to Mass Audiences
- **Status**: Informational (IETF Stream)
- **Published**: January 2025
- **Authors**: L. Giuliano, C. Lenart, R. Adam
- **Working Group**: Media OPerationS (MOPS), Operations and Management Area (OPS)
- **DOI**: `https://doi.org/10.17487/RFC9706`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Problem Statement (Sections 1, 3, 4)

RFC 9706 documents **TreeDN**, a decentralized, tree-based Content Delivery Network (CDN) architecture that combines Source-Specific Multicast (SSM) on multicast-capable networks with overlay tunneling (primarily Automatic Multicast Tunneling, AMT, RFC 7450) to reach receivers on unicast-only networks. TreeDN enables network operators to offer **Replication-as-a-Service (RaaS)** using existing router infrastructure without deploying dedicated unicast CDN edge server farms.

Live streaming to mass audiences (e.g., 4K/8K sports, Augmented Reality, real-time telemetry, or synchronized mass software/OS updates) differs sharply from on-demand video:

- **Strict Latency Sensitivity**: Playout buffers cannot absorb 1-2 minute delays; live sports and interactive experiences tolerate only seconds (often well below the traditional 5-10 second broadcast delay).
- **Step-Function Join Rates**: Millions of viewers tune in simultaneously rather than following smooth prime-time curves, causing severe bandwidth spikes for unicast CDNs.
- **Overcoming Historic Multicast Barriers (Section 5)**:
  - _All or Nothing_: Eliminated by AMT/LISP overlays tunneling across unicast-only hops.
  - _Too Complex_: Eliminated by using SSM-only routing (no shared trees, no network-layer source discovery).
  - _Chicken and Egg_: Eliminated because any Internet host with an AMT Gateway can immediately receive multicast streams through an AMT Relay.

## 2. TreeDN Architecture (Section 6)

TreeDN divides delivery into two interoperable domains:

### 2.1 Native On-Net Component (Section 6.2)

- **Mandatory Capability**: Source-Specific Multicast (SSM, RFC 4607), aligning with ASM deprecation (BCP 229 / RFC 8815).
- **Control Plane Options**: Typically PIM-SSM (subset of PIM-SM, RFC 7761), or alternatively mLDP (RFC 6388), Global Table Multicast (RFC 7716), BGP-based Multicast, or BGP-MVPN (RFC 6513) for VRF-based global routing.
- **Data Plane Options**: Native IP multicast, Bit Index Explicit Replication (BIER, RFC 8279), or Segment Routing Point-to-Multipoint (SR P2MP, RFC 9524).
- **Receiver Signaling**: Hosts signal `(S, G)` channel joins via IGMPv3 (RFC 3376, IPv4) or MLDv2 (RFC 3810, IPv6) after discovering the source and group out-of-band at the application layer, allowing last-hop routers to build Shortest-Path Trees (SPTs) directly.

### 2.2 Overlay Component for Unicast-Only Networks (Section 6.1)

- **AMT (RFC 7450)**: An **AMT Gateway** (thin client on the receiver) dynamically establishes a unicast tunnel to an **AMT Relay** at the border of a multicast-enabled TreeDN provider network.
- **Native-First Fallback**: Receivers SHOULD attempt native multicast join first and fall back to AMT at the application layer if no native multicast traffic arrives.
- **Optimal Relay Selection**: The AMT Gateway SHOULD select the topologically closest AMT Relay, e.g., using DNS Reverse IP AMT Discovery (RFC 8777 Section 3.1).
- **Alternative Overlays & Incremental Deployment**: LISP (RFC 9300) may also serve as an overlay. As duplicated unicast AMT tunnel traffic grows across non-multicast access networks, those operators gain a direct economic incentive to enable native multicast (RFC 9049 Section 4.3).

## 3. Replication-as-a-Service (RaaS) and Decentralization (Sections 7, 8)

- **Zero Dedicated CDN Appliances**: Routers with native AMT relay support replicate streams in-network without racking, powering, or cooling specialized edge servers.
- **Minimal Provider Coordination**: TreeDN providers forward packets without storing content files or managing application group keys; accounting only requires traffic volume and tunnel counts.
- **Democratized Content Sourcing**: Any host on a multicast-capable network or source-capable overlay transmits a single stream with near-zero marginal cost per additional receiver.

## 4. Transport-Layer Considerations (Section 9)

Because SSM is unidirectional UDP-based one-to-many delivery, applications pair TreeDN with complementary transport mechanisms:

| Requirement                                                                | TreeDN / Multicast Approach                                                                                                                           |
| :------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bidirectional Control, Telemetry, Ad Insertion, Key Delivery (Section 9.1) | Separate out-of-band unicast streams using standard unicast congestion control and authentication                                                     |
| Packet Loss Recovery & Reliability (Section 9.2)                           | Forward Error Correction (FEC; demonstrated recovery up to 5% loss / 400 ms outages in EUMETSAT) and NORM (RFC 5740)                                  |
| Adaptive Bitrate Streaming (Section 9.2)                                   | Multi-channel layered distribution (RFC 8085 Section 4.1) where receivers join rate-matched `(S, G)` channels; DVB-MABR / MAUD architectures          |
| Congestion Control (Section 9.2)                                           | TreeDN deployments MUST follow AMT congestion control guidelines (RFC 7450 Section 4.1.4.2); multicast apps SHOULD follow RFC 8085 Section 4.1        |
| Authorization & Confidentiality (Section 9.3)                              | End-to-end payload encryption with out-of-band group key distribution (e.g., G-IKEv2, DVB-MABR, MAUD) so unauthorized receivers cannot decode streams |

## 5. Production Deployments, Operations, Security, and IANA (Sections 10-13)

- **Operational Deployments (Section 10)**: EUMETCast Terrestrial over GEANT (native + global AMT relays with FEC, encryption, and unicast monitoring), the global Multicast Menu portal (`menu.treedn.net`), and the RARE NREN testbed combining BIER with AMT relays.
- **Operations (Section 11)**: Reuses existing PIM-SSM and AMT tooling. Router multicast forwarding caches (`(S, G)`, incoming/outgoing interfaces, forwarding rates) expose built-in flow visibility, and Reverse Path Forwarding (RPF) lets source BGP announcements influence distribution paths.
- **Security (Section 12)**: Introduces no new threats beyond SSM (RFC 4609, RFC 8815) and AMT (RFC 7450 Section 6). Note that AMT, IGMP, and MLD provide no native integrity, delivery guarantee, or join confidentiality (joined `(S, G)` pairs can reveal requested content).
- **IANA Considerations (Section 13)**: None (no IANA actions).

## 6. Architecture Checklist

- [ ] Native on-net domain uses SSM (RFC 4607) with IGMPv3/MLDv2 receiver signaling and no ASM shared-tree dependencies.
- [ ] Off-net receivers attempt native multicast first and fall back to AMT (RFC 7450) using topologically closest relay discovery (RFC 8777).
- [ ] Deployments enforce RFC 7450 Section 4.1.4.2 and RFC 8085 Section 4.1 congestion control guidelines.
- [ ] Bidirectional control, telemetry, and group key distribution run over authenticated unicast channels; paid/restricted streams are end-to-end encrypted.
