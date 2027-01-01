# STUNner v2.0 (Kubernetes Real-Time Media Gateway): Gateway API `UDPRoute` Allow-Lists, Linux/eBPF Kernel Offload, Open-Core Paywall Boundaries & vs. `eturnal`, `coturn` and `iroh-relay` for Fleet & `id` (2026)

- **Category**: Decentralization & Protocols — NAT Traversal, WebRTC Media Gateways & Cloud-Native Relays
- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Primary Targets**: [L7mp Technologies / STUNner 2.0](https://l7mp.io/), [STUNner Concepts Docs](https://docs.l7mp.io/en/stable/CONCEPTS/), [STUNner v2.0.0 Release Post (Oct 27, 2026)](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21), [Running STUNner in Production on Kubernetes (Aug 2026)](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)
- **Related Catalog Articles**:
  - [`eturnal` v1.12.3 Erlang/OTP STUN/TURN Server vs. `coturn`, `STUNner` & `iroh-relay`](./eturnal-v1123-erlang-otp-stun-turn-server-2025-2026-blacklist-peers-ssrf-defaults-prometheus-transport-auto-beam-ram-pitfalls-and-vs-coturn-stunner-and-iroh-relay-for-id-and-fleet-2026.md)
  - [STUN/TURN/ICE RFCs, `coturn` 4.9–4.18 CVE Hardening & Cloudflare TURN](./stun-rfc8489-turn-rfc8656-ice-rfc8445-trickle-rfc8838-coturn-49-to-418-cve-hardening-and-cloudflare-turn-2026-vs-iroh-relays-derp-and-masque-for-id-and-fleet-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
  - [Iroh 1.5–1.7 Post-Quantum X25519MLKEM768 & Relay v3](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [Iroh Live & MoQ 0.22 vs. WebRTC for `id` & ROC Arcade](./iroh-live-and-moq-022-dec-2026-moq-lite-07-moq-transport-noq-rcan-access-android-ahardwarebuffer-and-vs-iroh-roq-webrtc-for-id-and-roc-arcade-2026.md)
  - [Rust Sans-I/O WebRTC (`webrtc-rs` 0.21 vs. `str0m` / `dimpl`)](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)
  - [HTTP/3 MASQUE (RFC 9298 / RFC 9484) vs. Iroh Relays](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
  - [Cloudflare MoQ Draft-18 & `moq-rs` vs. WebRTC](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)
- **Program Refs**: `Refs #20785`
- **Last Researched**: 2027-01-01

---

## 1. Executive Summary

**STUNner** (by Budapest-based L7mp Technologies) began as a Kubernetes-native WebRTC STUN/TURN ingress built on Go (`pion/turn`) and the **Kubernetes Gateway API**. With **STUNner v2.0.0** (released **October 27, 2026**), it expanded into a general-purpose **Kubernetes real-time media gateway** supporting WebRTC TURN, beta SIP/VoIP RTP/UDP ingestion, beta SRT live video routing, RTSP camera restreamers (MediaMTX, go2rtc, Frigate), a `TURNRoute` TURN-proxy CRD, and **Linux/eBPF kernel offload** across all UDP-based media flows ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21), [l7mp.io](https://l7mp.io/)).

For **Fleet** (Kubernetes / Talos Linux) and **`id`**, STUNner solves a genuine Kubernetes pain point—exposing dynamic, ephemeral-port WebRTC media pods (such as LiveKit, MediaMTX, or Frigate) behind a **single public UDP/TCP/TLS port** without `hostNetwork: true`—but introduces a **sharp open-core paywall**: in v2.0's unified release line, the free tier caps eBPF kernel offloads at **10** and gates **HA operator leader election**, **dual-stack IPv4/IPv6**, **DaemonSet deployments**, **user quotas**, and **post-quantum TLS** behind paid Member/Enterprise licenses (up to €5,000/month) ([l7mp.io](https://l7mp.io/)).

---

## 2. History & Release Evolution (2022–2026)

- **Origin & GA (`v1.0.0`, Oct 31, 2024)**: Launched in 2022 as a Kubernetes ingress gateway for WebRTC; reached GA in October 2024 with managed dataplane lifecycles, graceful scale-down, and 8 reference demos covering conferencing, cloud gaming, and desktop streaming ([STUNner goes GA](https://medium.com/l7mp-technologies/stunner-goes-ga-the-journey-so-far-and-the-future-ahead-b3c4c800926b)).
- **Managed Dataplane & Commercial eBPF Offload (`v1.1.0`, May 6–7, 2025)**: Removed the legacy standalone `stunner` dataplane Helm chart so `stunner-gateway-operator` owns dataplane lifecycle exclusively; introduced the commercial Linux/eBPF TURN accelerator after Go's memory-managed runtime proved a bottleneck at carrier scale ([STUNner v1.1.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v1-1-0-f439f9bf9ae4)).
- **Hardening & Scale (`v1.2.0` / `v1.2.1`, May–Jun 2026)**: Security hardening, improved observability, and operator performance at scale ([l7mp.io](https://l7mp.io/), [Artifact Hub](https://artifacthub.io/packages/helm/stunner/stunner-premium)).
- **Unified Open-Core Media Gateway (`v2.0.0`, Oct 27, 2026)**: Collapsed the confusing dual open-source/premium image split into a **single release line** unlocked by license keys; migrated to a native v2 dataplane config format (deprecating v1); added beta SIP/VoIP, beta SRT, RTSP restreamer patterns, `TURNRoute` TURN-to-TURN proxying, expanded eBPF offload to SRT/SIP/L4 UDP, and shipped `mediactl` with ITU-T G.107 E-model R-factor/MOS diagnostics ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).

---

## 3. Architecture & Gateway API Resource Model

### 3.1 Control Plane (`stunner-gateway-operator`) vs. Data Plane (`stunnerd`)

1. **Control Plane**: Watches Kubernetes Gateway API objects (`GatewayClass`, `GatewayConfig`, `Secret`, `Gateway`, `UDPRoute`, `StaticService` for external targets, and v2.0 `TURNRoute`), renders a per-Gateway dataplane configuration, and pushes updates via CDS to managed `stunnerd` pods ([STUNner Concepts](https://docs.l7mp.io/en/stable/CONCEPTS/), [Context7 STUNner](https://context7.com/websites/deepwiki_l7mp_stunner)).
2. **Data Plane (`stunnerd` Deployment + `LoadBalancer` Service)**: For every `Gateway`, the operator spawns a dedicated `stunnerd` Deployment (built on Go + `pion/turn`) and a dedicated `LoadBalancer` Service in the **media server's namespace** (not the operator's system namespace) ([WebRTC.ventures Aug 2026](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)).
3. **Authentication Service**: Ancillary service generating short-lived ephemeral TURN REST credentials and complete ICE server configs for clients ([STUNner Concepts](https://docs.l7mp.io/en/stable/CONCEPTS/)).

### 3.2 Crucial Mental Model: Relay Allow-List, Not a Load Balancer

Production operators frequently misread STUNner's `UDPRoute` as a round-robin load-balancer pool. In reality, **STUNner does not load-balance media** ([WebRTC.ventures Aug 2026](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)):

- The client already selects its target media pod via signaling (ICE candidates).
- A `UDPRoute` backend reference acts strictly as a **permission allow-list** specifying which pod IPs `stunnerd` is allowed to relay packets to—which is why `UDPRoute` intentionally omits a fixed backend port field.
- This inherently enforces **pod-scoped SSRF protection** inside Kubernetes (unlike an unconfigured `coturn` instance), while still letting pods run without `hostNetwork: true` or wide `NodePort` ranges.

### 3.3 eBPF Kernel Offload & `mediactl`

- **Kernel Fast Path**: In v1.1+, L7mp introduced a Linux/eBPF TURN offload to bypass Go userspace packet copying; v2.0 extends kernel offload to **TURN channels, SRT streams, SIP RTP/RTCP media, and plain UDP L4 flows** ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).
- **Vendor Benchmarks (Unverified Independently)**: L7mp claims >100× CPU reduction vs. userspace Go, **5 million TURN packets/sec**, and **>100 Gbps TURN/UDP** on a single Linux server ([STUNner v1.1.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v1-1-0-f439f9bf9ae4), [STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).
- **Diagnostics (`mediactl`)**: Addresses Gateways and Services via `k8s://` URIs and reports packet loss, jitter, RTT, and ITU-T G.107 E-model R-factor / MOS scores ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).

---

## 4. Open-Core Paywall & Comparison Matrix

| Dimension                   | STUNner v2.0 (Free Tier)                   | STUNner v2.0 (Member / Enterprise)           | `eturnal` v1.12.3 (Apache-2.0)          | `coturn` 4.x (BSD-3)      | `iroh-relay` (MIT/Apache-2.0)         |
| :-------------------------- | :----------------------------------------- | :------------------------------------------- | :-------------------------------------- | :------------------------ | :------------------------------------ |
| **Runtime & Memory Safety** | Go (`pion/turn`)                           | Go + Linux/eBPF kernel offload               | Erlang/OTP (BEAM VM)                    | C (historical CVE burden) | Rust (QUIC/HTTP relay)                |
| **Kubernetes Integration**  | Native Gateway API (`UDPRoute` allow-list) | + **HA operator** & **DaemonSet** mode       | Standard Deployment/DaemonSet           | Manual / `hostNetwork`    | Standard Deployment/DaemonSet         |
| **eBPF / Fast Path**        | **Capped at 10 kernel offloads**           | 100 (Member) / Unlimited (€5k/mo Enterprise) | Userspace BEAM                          | Userspace C               | Userspace Rust (QUIC direct-first)    |
| **Dual-Stack IPv4/IPv6**    | **Gated (Member+)**                        | Included                                     | Included (free)                         | Included (free)           | Included (free)                       |
| **Post-Quantum TLS**        | **Gated (Member+)**                        | Included                                     | OpenSSL/Erlang TLS                      | OpenSSL                   | Native `X25519MLKEM768` (`iroh` 1.5+) |
| **User Quotas / DDoS Caps** | **Gated (Member+)**                        | Included                                     | Included (`max_bps`, `blacklist_peers`) | Included                  | Rate limits / relay auth              |
| **Primary Protocol Scope**  | WebRTC TURN (+ 1 SIP, 1 SRT beta)          | WebRTC TURN, SIP, SRT, `TURNRoute`           | STUN/TURN (UDP/TCP/TLS `auto`)          | Full STUN/TURN/DTLS RFCs  | Native QUIC P2P (`id`/Fleet)          |

_Sources_: [l7mp.io Pricing & Tiers](https://l7mp.io/), [STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21), [coTurn vs. STUNner](https://medium.com/l7mp-technologies/open-source-turn-server-showdown-coturn-vs-stunner-da3a02a2fc9d), [`eturnal` catalog article](./eturnal-v1123-erlang-otp-stun-turn-server-2025-2026-blacklist-peers-ssrf-defaults-prometheus-transport-auto-beam-ram-pitfalls-and-vs-coturn-stunner-and-iroh-relay-for-id-and-fleet-2026.md).

---

## 5. Failure Modes & Production Operational Gotchas

1. **Free-Tier Production Cliffs**: Running STUNner Free in production lacks **HA operator leader election**, **dual-stack IPv4/IPv6**, **user quotas**, **DaemonSet mode**, and caps eBPF offload at **10 flows**—meaning high-traffic or IPv6-capable clusters either fall back to Go userspace overhead or require a paid Member/Enterprise license ([l7mp.io](https://l7mp.io/)).
2. **Mixed-Protocol Single-Port Cloud LB Limitations**: Serving UDP and TCP TURN on port `3478` requires explicit cloud load-balancer support plus `stunner.l7mp.io/enable-mixed-protocol-lb: "true"`; otherwise operators must provision two separate endpoints. Additionally, `loadBalancerClass` is immutable once the Gateway Service is created ([WebRTC.ventures Aug 2026](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)).
3. **v1 → v2 Fresh-Install Recommendation**: L7mp recommends a **fresh installation** rather than an in-place upgrade for v2.0.0 due to the native v2 dataplane config schema and unified open-core chart consolidation ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).
4. **Namespace & Resource-Chain Debugging**: Because `stunnerd` pods live in the media server's namespace rather than the operator namespace, troubleshooting requires walking the full chain (`GatewayClass` → `GatewayConfig` → `Secret` → `Gateway` → `UDPRoute` → generated `Service`) ([WebRTC.ventures Aug 2026](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)).

---

## 6. Cross-Platform, Browser/Wasm & Android Implications

- **Zero Client-Side SDK Lock-In**: Because STUNner speaks standard RFC 8489/8656 STUN/TURN (and standard SIP/SRT), browser WebRTC, Wasm, and Android clients connect using ordinary `RTCPeerConnection` ICE configs with no proprietary client library.
- **Homelab Camera & Live-Stream Ingress**: STUNner v2.0's documented pattern of running `MediaMTX`, `go2rtc`, or `Frigate` in standard Kubernetes pods and exposing browser WebRTC streams over a single TURN port cleanly solves LAN-to-mobile video streaming without punching firewall holes ([STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).

---

## 7. Concrete Relevance to Our Projects (`id`, Fleet, Homelab, Launchpad)

- **Keep `iroh-relay` for `id` & Native QUIC**: `iroh-relay` already provides open-source Rust relaying with native post-quantum `X25519MLKEM768` (`iroh` 1.5+) and zero open-core paywalls.
- **Decision Rule for WebRTC Media on Fleet / Talos K8s**:
  - Choose **STUNner v2.0 (Free)** for small-scale or homelab Kubernetes/Talos clusters running in-cluster WebRTC media servers (`LiveKit`, `MediaMTX`, `Frigate`, `go2rtc`) where Gateway API `UDPRoute` pod allow-listing and single-port ingress eliminate `hostNetwork: true`.
  - Choose **`eturnal` v1.12.3 (Apache-2.0)** (or **Cloudflare TURN** for edge bursts) whenever you need **dual-stack IPv4/IPv6**, **user quotas**, or **high-concurrency free self-hosted TURN** without hitting STUNner's 10-offload / single-replica-operator free-tier gates.
- **Adopt the `UDPRoute` Allow-List Pattern**: Even outside STUNner, Fleet's own relay/ingress policies should treat backend route references as **explicit pod-IP allow-lists** rather than unrestricted internal CIDR forwarding to eliminate TURN-to-metadata SSRF.

---

## 8. Fact / Claim / Speculation Separation

- **Verified Facts**: STUNner v1.0.0 GA (Oct 31, 2024), v1.1.0 managed-only dataplane (May 6–7, 2025), v1.2.0/1.2.1 (May–Jun 2026), v2.0.0 unified open-core release (Oct 27, 2026), Gateway API `UDPRoute` allow-list architecture, `stunner.l7mp.io/enable-mixed-protocol-lb` annotation, and exact Free / Member / Enterprise (€5,000/mo) feature gates ([l7mp.io](https://l7mp.io/), [STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21), [WebRTC.ventures](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)).
- **Vendor Claims (Not Independently Benchmarked)**: >100× CPU reduction, 5 million TURN packets/sec, and >100 Gbps TURN/UDP throughput via L7mp's Linux/eBPF kernel offload ([STUNner v1.1.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v1-1-0-f439f9bf9ae4), [STUNner v2.0.0](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)).
- **Architectural Recommendation**: Scoping STUNner Free to small/homelab K8s media servers while reserving `eturnal` / Cloudflare TURN for dual-stack/high-scale WebRTC and `iroh-relay` for `id`/Fleet QUIC.

---

## 9. Primary Citations & Links

1. [L7mp Technologies — STUNner 2.0 Overview & Open-Core Tier Matrix](https://l7mp.io/)
2. [What's New in STUNner v2.0.0? (Oct 27, 2026, L7mp Technologies)](https://medium.com/l7mp-technologies/whats-new-in-stunner-v2-0-0-64f02fe32f21)
3. [What's New in STUNner v1.1.0? (May 7, 2025, L7mp Technologies)](https://medium.com/l7mp-technologies/whats-new-in-stunner-v1-1-0-f439f9bf9ae4)
4. [STUNner goes GA: v1.0.0 (Oct 31, 2024, L7mp Technologies)](https://medium.com/l7mp-technologies/stunner-goes-ga-the-journey-so-far-and-the-future-ahead-b3c4c800926b)
5. [STUNner Official Documentation — Concepts](https://docs.l7mp.io/en/stable/CONCEPTS/)
6. [WebRTC.ventures — Running STUNner in Production on Kubernetes (Aug 7, 2026)](https://webrtc.ventures/2026/08/stunner-production-kubernetes/)
7. [Open-Source TURN Server Showdown: coTurn vs. STUNner (L7mp Technologies)](https://medium.com/l7mp-technologies/open-source-turn-server-showdown-coturn-vs-stunner-da3a02a2fc9d)
8. [Artifact Hub — `stunner-premium` Release History (v1.0.0–v1.2.1)](https://artifacthub.io/packages/helm/stunner/stunner-premium)
