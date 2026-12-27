---
slug: masque-connect-udp-ip-homelab-tunnels
title: "MASQUE (CONNECT-UDP / CONNECT-IP) + Multipath QUIC for NAT-Traversing Homelab Tunnels"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - http3-webtransport-masque-multipath-quic-2026.md
  - masque-connect-ip-rfc9484-mesh-tunneling.md
  - rfc9297-rfc9298-http3-datagrams-masque-connect-udp.md
  - multipath-quic-http3-priorities-runtimes.md
  - p2p-nat-traversal-hole-punching-derp-iroh-relays.md
  - tailscale-peer-relays-ga-derp-nat-traversal-2026.md
---

# MASQUE (`CONNECT-UDP` / `CONNECT-IP`) + Multipath QUIC for NAT-Traversing Homelab Tunnels

## Executive Summary

**MASQUE** (Multiplexed Application Substrate over QUIC Encryption) is a family of IETF standards—anchored by **HTTP Datagrams & the Capsule Protocol (`RFC 9297`)**, **`CONNECT-UDP` (`RFC 9298`)**, and **`CONNECT-IP` (`RFC 9484`)**—that tunnels UDP datagrams and full IP packets inside standard HTTP/3 (or HTTP/2 fallback) traffic over port 443. On the wire, a MASQUE tunnel looks indistinguishable from ordinary HTTPS/HTTP/3 web traffic, allowing homelab and `Fleet` nodes to traverse restrictive corporate, hotel, or CGNAT firewalls that block raw WireGuard UDP ports. When paired with **Multipath QUIC (`draft-ietf-quic-multipath`)** and **HTTP Extensible Prioritization Scheme (`EPS`)** cooperative scheduling—demonstrated in two July 2026 ANRW papers from TUM (`Nada` cooperative scheduling and `quiche`-based reliable MASQUE VPNs with Tetrys FEC)—proxied traffic inherits seamless Wi-Fi/cellular handoff, path aggregation, and selective loss recovery without modifying destination servers. The main operational trade-offs are **tighter MTU budgets** (Cloudflare One's WARP MASQUE requires >= 1281 bytes for PMTUD and >= 1361 bytes for IPv6, adding 53 bytes of MASQUE encapsulation on top of 28 bytes of IP/UDP headers) and **nested congestion/retransmission hazards** when reliable HTTP/3 capsule streams wrap inner TCP or QUIC flows.

## Architecture, History & Standards Evolution

1. **Core IETF Foundation (`2022–2023`)**:
   - **`RFC 9297` (HTTP Datagrams & the Capsule Protocol)**: Defines unreliable HTTP/3 `DATAGRAM` frames (mapped onto QUIC datagrams) alongside a reliable **Capsule Protocol** carried over the HTTP request/response data stream for control signaling and reliable fallback.
   - **`RFC 9298` (`CONNECT-UDP`, August 2022)**: Uses HTTP Extended `CONNECT` (`:method = CONNECT`, `:protocol = connect-udp`) over HTTP/2 or HTTP/3 (or `Upgrade: connect-udp` on HTTP/1.1) to open a proxy-managed UDP socket tied to the request stream lifetime. Proxied UDP payloads use HTTP Datagrams with Context ID `0`.
   - **`RFC 9484` (`CONNECT-IP`, October 2023)**: Extends the same substrate to full Layer-3 IP packet tunneling (`connect-ip`), enabling complete VPNs (e.g., Cloudflare WARP over MASQUE) with IP assignment and route advertisement via capsules.
2. **2025–2026 Extensions & Research**:
   - **Bound UDP (`draft-ietf-masque-connect-udp-listen`, Aug 2026)**: Extends `CONNECT-UDP` so a single HTTP request can send/receive UDP payloads across multiple remote hosts, reducing per-flow proxy setup overhead for peer-to-peer NAT traversal.
   - **Multipath QUIC (`draft-ietf-quic-multipath-16`, Aug 2025+)**: Assigns monotonic `Path ID`s (`0` for initial path) with **per-path packet number spaces** and independent congestion controllers, allowing simultaneous Wi-Fi + cellular transmission and hitless handoff.
   - **Cooperative Multipath MASQUE (`Petri et al., ANRW '26`, July 20, 2026)**: Repurposes HTTP/3 **EPS** (`u` urgency, `i` incremental) with a custom connection-level parameter (`sched=eps-aware-ecf`) in their open-source `tokio-quiche` implementation (`Nada`), letting the client dynamically select flow-aware proxy schedulers rather than suffering head-of-line delays from static Round Robin across heterogeneous paths.
   - **Reliable VPNs with MASQUE (`Holzinger et al., ANRW '26`, July 20, 2026)**: Evaluates a `quiche`-based MASQUE VPN prototype with nested overlays and experimental **Tetrys convolutional FEC** against WireGuard and OpenVPN under emulated WAN impairments (bottleneck, random loss, burst loss, high delay).

## Protocol Mechanics, MTU Math & Capsule Loss Recovery

### Encapsulation & Path MTU Budget

Because MASQUE nests an inner packet inside QUIC + HTTP/3 Datagram framing + outer UDP/IP, outer datagrams easily exceed narrow-path MTUs (PPPoE 1492, LTE/5G 1280–1420, nested VPNs):

- **Cloudflare One Client (WARP MASQUE) Verified Overhead**:
  - **PMTUD Minimum Path MTU**: **1281 bytes** = `1200` bytes (minimum QUIC datagram) + `53` bytes (WARP MASQUE encapsulation) + `28` bytes (IP/UDP headers).
  - **IPv6 Tunnel Minimum Path MTU**: **1361 bytes** = `1280` bytes (minimum IPv6 packet) + `53` bytes (WARP MASQUE encapsulation) + `28` bytes (IP/UDP headers). Below 1361 bytes with PMTUD enabled, Cloudflare One automatically disables IPv6 on the tunnel interface, and WebRTC degrades progressively.
  - **PMTUD Overhead**: Active PMTUD probes generate roughly **25 MB/day** per device and are disabled by default on iOS, Android, and ChromeOS unless enabled via MDM.
  - **Silent Drop Failure Mode**: When fragmentation is disallowed and an outer QUIC datagram exceeds path MTU without working ICMP Packet Too Big / DPLPMTUD, packets drop silently—breaking inner IPv6 or full-size TCP segments.

### Unreliable Datagrams vs. Capsule Stream Reliability & FEC

A critical design question for homelab tunnels is **when to carry inner packets as unreliable QUIC datagrams vs. reliable HTTP/3 capsules or FEC-protected streams**:

1. **Default Unreliable `DATAGRAM` Mode (Best for Inner TCP / QUIC)**: When the inner payload is already congestion-controlled and reliable (SSH, HTTPS, inner QUIC/Iroh), outer retransmission causes classic **TCP-over-TCP meltdown** (double retransmission, inflated RTT estimates, and synchronized congestion collapse—explicitly warned in `RFC 9298`). Unreliable HTTP/3 datagrams preserve end-to-end congestion signals.
2. **Capsule-Level Reliability / Tetrys FEC (Targeted Use Only)**: In the TUM ANRW '26 study (`Holzinger et al.`), well-tuned **Tetrys convolutional FEC** over QUIC reduced loss-induced tail delay on impaired WAN links (random/burst loss) without stalling behind full-RTT retransmissions. Similarly, `Petri et al.` showed that reliable capsule streams with EPS `u` (urgency) and `i` (incremental) hints reduce completion times for prioritized short flows when the outer hop is lossy—**provided** the inner protocol is unreliable (e.g., raw UDP telemetry, legacy control frames) or the proxy explicitly isolates flow scheduling.

## Trade-Offs: MASQUE vs. Tailscale DERP / Peer Relays vs. Iroh Relays

| Dimension              | MASQUE (`CONNECT-UDP` / `CONNECT-IP` + MPQUIC)                         | Tailscale (WireGuard + DERP / Peer Relays)                 | Iroh (Direct QUIC + Magic Socket + Relay)                                        |
| ---------------------- | ---------------------------------------------------------------------- | ---------------------------------------------------------- | -------------------------------------------------------------------------------- |
| Wire Appearance        | Standard HTTP/3 (UDP/443) or HTTP/2 (TCP/443)                          | Raw WireGuard UDP; TLS/TCP/443 DERP fallback               | Raw QUIC UDP + HTTPS/WebSocket relay fallback                                    |
| Firewall Traversal     | Excellent (blends with CDN/browser HTTP/3)                             | Strong (DERP over 443), but UDP blocked on strict LANs     | Strong via relay; direct needs UDP holepunching                                  |
| Direct P2P Path        | Proxy-centric (client → proxy → target; `connect-udp-listen` aids P2P) | Direct WireGuard after holepunching; Peer Relays for LANs  | Direct QUIC after holepunching; adopting `QUIC-MULTIPATH` + `QUIC-NAT-TRAVERSAL` |
| Multihoming / Handoff  | Native via MPQUIC (`Path ID`s + EPS cooperative scheduling)            | Roaming via WireGuard endpoint update (single active path) | Migrating from single-best-path magic socket to native `QUIC-MULTIPATH`          |
| Self-Hosted Ergonomics | Emerging (`tokio-quiche`/`Nada`, `sing-box`, Cloudflare WARP)          | Turnkey (`tailscaled`, `headscale`, custom DERP)           | Embeddable Rust crate (`iroh`) for app-level P2P                                 |
| MTU Overhead           | High (~53 B MASQUE + 28 B IP/UDP; >=1361 B for IPv6)                   | Moderate (~60–80 B WireGuard overhead)                     | QUIC framing per app stream (no L3 IP-in-IP tax)                                 |

### Key Operational Failure Modes

1. **Heterogeneous Multipath Out-of-Order Stalls**: Under static Round Robin (`RR`) across a fast Wi-Fi link and a high-latency cellular link, `Petri et al.` demonstrated that `RR` forces traffic onto the slow path, causing severe out-of-order arrivals and degraded completion times unless an EPS-aware or lowest-RTT/ECF scheduler is negotiated.
2. **Sleep/Wake Session Resets**: Client stacks such as `sing-box` / WARP MASQUE tear down outer HTTP/3 sessions across OS sleep/wake cycles, requiring fast 0-RTT/session-resumption reconnect logic for long-lived SSH or homelab mounts.
3. **UDP Blocking Forces HTTP/2 TCP Fallback**: On networks that block all UDP/443, MASQUE falls back to HTTP/2 over TCP/443 using Capsule framing—immediately re-introducing TCP-over-TCP head-of-line blocking if inner traffic is TCP.

## Cross-Platform, Wasm & Android Implications

- **Android & iOS Mobile Clients**: Mobile devices are the primary beneficiaries of **MPQUIC + MASQUE** (seamless Wi-Fi ↔ 5G handoff without dropping homelab SSH or `id` sync sessions), but Cloudflare's docs confirm PMTUD is disabled by default on Android, iOS, and ChromeOS—meaning custom homelab clients must implement DPLPMTUD or clamp inner tunnel MTU conservatively (~1280 bytes for IPv4-only, or test >= 1361 bytes before enabling IPv6).
- **WebAssembly / Browser Clients**: Browsers do not expose raw `CONNECT-IP` sockets to web apps, but `WebTransport` over HTTP/3 shares the exact same `RFC 9297` HTTP Datagram + Capsule foundation (see [`http3-webtransport-masque-multipath-quic-2026.md`](http3-webtransport-masque-multipath-quic-2026.md)), enabling a unified Rust/QUIC edge proxy to serve both browser Wasm (`WebTransport`) and native CLI/mobile (`MASQUE`) clients on port 443.
- **Linux Homelab / Nix Appliances**: Rust `quiche` / `tokio-quiche` (`Nada`) and `sing-box` run cleanly on Linux x86_64/ARM64 nodes without kernel-module dependencies, making userspace MASQUE proxies easy to package in Nix.

## Verification Status: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts (Primary Sources)**:
  - `RFC 9298` (`CONNECT-UDP`, Aug 2022) and `RFC 9484` (`CONNECT-IP`, Oct 2023) build on `RFC 9297` HTTP Datagrams & the Capsule Protocol; `RFC 9298` explicitly notes that double retransmission can reduce performance ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
  - `draft-ietf-quic-multipath-16` (Aug 21, 2025) defines monotonic `Path ID`s (starting at `0`) with separate packet number spaces per path ([IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-quic-multipath/16/)).
  - `Petri et al.` (ANRW '26, July 20, 2026) implemented `Nada` (`tokio-quiche`) with EPS cooperative scheduling (`u=0,i,sched=eps-aware-ecf`), showing Round Robin degrades sharply on heterogeneous paths while EPS-aware scheduling preserves flow completion order ([TUM ANRW '26 Paper](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf), [IETF 126 Slides](https://datatracker.ietf.org/meeting/126/materials/slides-126-anrw-transport-and-media-u-and-i-00)).
  - `Holzinger et al.` (ANRW '26, July 20, 2026) evaluated a `quiche`-based MASQUE VPN with Tetrys FEC against WireGuard and OpenVPN, finding suitably configured FEC reduces loss-induced delay ([TUM ANRW '26 Paper](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)).
  - Cloudflare One's WARP MASQUE requires >= 1281 bytes path MTU for PMTUD (`1200 + 53 + 28`) and >= 1361 bytes for IPv6 (`1280 + 53 + 28`), generates ~25 MB/day of PMTUD probes when enabled, and defaults PMTUD to disabled on iOS/Android/ChromeOS ([Cloudflare One PMTUD Docs](https://developers.cloudflare.com/cloudflare-one/team-and-resources/devices/cloudflare-one-client/deployment/mdm-deployment/path-mtu-discovery/)).
  - `Iroh` is upgrading its QUIC networking stack to adopt `QUIC-MULTIPATH` and `QUIC-NAT-TRAVERSAL` for per-path congestion control across relay + Wi-Fi + cellular paths ([Iroh Blog](https://www.iroh.computer/blog/iroh-on-QUIC-multipath)).
- **Vendor / Prototype Claims**:
  - `Nada` and `Holzinger et al.` prototypes use experimental/early-2025 `quiche` multipath forks; production throughput parity with kernel WireGuard on 10 Gbps+ homelab links is not yet established.
- **Speculation / Open Local Verification**:
  - Real-world latency and throughput of a self-hosted `Nada` / `CONNECT-IP` proxy on the homelab Threadripper cluster vs. existing Tailscale/Headscale DERP and `Iroh` relays has **not** been benchmarked locally.

## Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Fleet` (Homelab Access & Remote Mesh)**: Do **not** replace Tailscale/WireGuard as the primary `Fleet` L3 mesh yet; instead, evaluate MASQUE (`CONNECT-IP` via Cloudflare WARP or a self-hosted `CONNECT-UDP` edge proxy on port 443) as a **censorship/firewall-resilient ingress fallback** when traveling on networks that block WireGuard UDP.
- **`id` (P2P Sync & `Iroh` Transport)**: `id` already aligns with `Iroh`'s direct QUIC model. Tracking `Iroh`'s `QUIC-MULTIPATH` + `QUIC-NAT-TRAVERSAL` rollout delivers Wi-Fi/cellular handoff natively at the application layer without paying MASQUE's L3 IP-in-IP MTU tax.
- **`Launchpad` & `Super`**: A shared HTTP/3 edge daemon (`quiche`/`quinn`) fronted by `Super` can simultaneously terminate browser `WebTransport` sessions for `Launchpad` and `MASQUE` `CONNECT-UDP` relays for remote developer tooling on a single UDP/TCP 443 port.
- **`Roc`**: Pure `Roc` networking platforms remain transport-agnostic; exposing unreliable datagrams vs. reliable streams cleanly lets a `Roc` host swap between direct QUIC, `WebTransport`, and `MASQUE` without touching application logic.

## Primary Citations

1. [IETF — `RFC 9298`: Proxying UDP in HTTP (`CONNECT-UDP`, Aug 2022)](https://www.rfc-editor.org/info/rfc9298/)
2. [IETF — `draft-ietf-masque-connect-udp-listen`: Proxying Bound UDP in HTTP (Aug 24, 2026)](https://ietf-wg-masque.github.io/draft-ietf-masque-connect-udp-listen/draft-ietf-masque-connect-udp-listen.html)
3. [IETF — `draft-ietf-quic-multipath-16`: Multipath Extension for QUIC (Aug 21, 2025)](https://datatracker.ietf.org/doc/draft-ietf-quic-multipath/16/)
4. [TUM / ANRW '26 — `u and i`: Cooperative Multipath MASQUE Scheduling with HTTP/3 Prioritization (Petri et al., July 20, 2026, PDF)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf)
5. [IETF 126 / ANRW '26 Slides — Cooperative Multipath MASQUE Scheduling (`Nada`, July 20, 2026)](https://datatracker.ietf.org/meeting/126/materials/slides-126-anrw-transport-and-media-u-and-i-00)
6. [TUM / ANRW '26 — Reliable Virtual Private Networks with MASQUE (Holzinger et al., July 20, 2026, PDF)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)
7. [Cloudflare One Docs — Path MTU Discovery (`PMTUD`) & WARP MASQUE Minimum MTUs (Nov 18, 2026)](https://developers.cloudflare.com/cloudflare-one/team-and-resources/devices/cloudflare-one-client/deployment/mdm-deployment/path-mtu-discovery/)
8. [Iroh Blog — `iroh` on QUIC Multipath (Aug 5, 2025)](https://www.iroh.computer/blog/iroh-on-QUIC-multipath)
