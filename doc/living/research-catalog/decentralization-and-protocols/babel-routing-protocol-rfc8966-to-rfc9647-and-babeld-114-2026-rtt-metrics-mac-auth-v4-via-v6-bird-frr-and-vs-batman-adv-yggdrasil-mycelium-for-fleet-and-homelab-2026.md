# Babel Routing Protocol (RFC 8966–9647) & `babeld 1.14` (2026): Loop-Free Distance-Vector Mesh Routing, RFC 9616 RTT Metrics, RFC 8967/9467 MAC Auth, v4-via-v6, BIRD/FRR, and Comparison vs. B.A.T.M.A.N.-adv, Yggdrasil & Mycelium

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Tracking Issue**: `Refs #20785`
- **Target Projects**: `fleet`, `id`, homelab WireGuard / IPv6 underlay & overlay meshes
- **Last Verified**: 2027-01-02
- **Status**: Active research reference (static audit complete; producer-side)

## Executive Summary

**Babel** ([RFC 8966](https://datatracker.ietf.org/group/babel/)) is an IETF Proposed Standard Layer-3 loop-avoiding distance-vector routing protocol designed specifically for **hybrid networks** — combining stable wired backbones, lossy wireless links, and encrypted overlay tunnels (such as WireGuard or [GotaTun](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)). Unlike classical RIP, Babel enforces strict **feasibility conditions** (inspired by EIGRP/DSDV) and sequence-number requests to guarantee loop-free convergence and avoid routing starvation, while keeping packet state small and completely decoupled from global BGP ASN coordination or centralized control planes.

Between 2021 and 2026, the IETF Babel WG (now maintained under the MANET WG) completed a mature extension suite spanning **MAC authentication (`RFC 8967` / `RFC 9467`)**, **source-specific routing (`RFC 9079`)**, **IPv4-via-IPv6 (`RFC 9229`)**, **delay/RTT-based metrics (`RFC 9616`, Sept 2024)**, and **YANG management (`RFC 9647`, Oct 2024)**, with active 2026 work exploring Babel over Layer-2 Wi-Fi meshes (`draft-eastlake-manet-babel-wi-fi-00`, July 2026). On the implementation side, Juliusz Chroboczek's reference daemon shipped **`babeld 1.14`** on June 20, 2026 (adding a behavioral regression test suite, `router-id` install filters, and late-2026 rejection of IPv4-mapped IPv6 prefixes), alongside production reimplementations in **BIRD**, **FRR**, and **ThreeFold Mycelium**. For `developing-today/code`, Babel is the cleanest standards-based L3 control plane for multi-site WireGuard homelab meshes and hybrid edge/fleet underlays when centralized Tailscale/Headscale coordination is undesirable.

## IETF Standards & Extension Suite (RFC 8965 – RFC 9647)

The complete IETF Babel specification family is tracked in the [IETF Babel WG Datatracker](https://datatracker.ietf.org/group/babel/) and [IANA Babel Protocol Registries](https://www.iana.org/assignments/babel).

| RFC / Draft                               | Date                | Status            | Role & Architectural Significance                                                                                                                                                 |
| :---------------------------------------- | :------------------ | :---------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RFC 8965**                              | Jan 2021            | Informational     | Applicability guidance for hybrid wired/wireless and overlay networks.                                                                                                            |
| **RFC 8966**                              | Jan 2021            | Proposed Standard | Core loop-avoiding distance-vector protocol (UDP/6696, link-local IPv6 multicast, Hello/IHU/Update/Route Request/Seqno Request TLVs, feasibility condition).                      |
| **RFC 8967** + **RFC 9467**               | Jan 2021 / Jan 2024 | Proposed Standard | Replay-proof HMAC/BLAKE2s MAC authentication (`TLV 16`) with relaxed packet-counter verification (`RFC 9467`) for reordered wireless/tunnel links.                                |
| **RFC 8968**                              | Jan 2021            | Proposed Standard | Babel over DTLS when transport confidentiality is needed beyond MAC authentication.                                                                                               |
| **RFC 9079**                              | Aug 2021            | Proposed Standard | **Source-Specific Routing** (`Sub-TLV 128`) enabling cheap multi-ISP / multi-exit multihoming without NAT.                                                                        |
| **RFC 9229**                              | May 2022            | Experimental      | **`v4-via-v6`** (`AE Type 4`): routes IPv4 prefixes across IPv6-only intermediate hops with zero IPv4 transit addresses.                                                          |
| **RFC 9616**                              | Sept 2024           | Proposed Standard | **Delay-Based (RTT) Metric Extension** (`Sub-TLV Type 3`): measures neighbor RTT asynchronously without synchronized clocks to prefer low-latency overlay tunnels.                |
| **RFC 9647**                              | Oct 2024            | Proposed Standard | Standardized YANG data model for declarative router configuration and telemetry.                                                                                                  |
| **`draft-eastlake-manet-babel-wi-fi-00`** | July 2026           | Individual Draft  | Early exploration of running Babel over 48-bit IEEE 802.11 MAC addresses for L2 Wi-Fi meshes ([Datatracker](https://datatracker.ietf.org/doc/draft-eastlake-manet-babel-wi-fi/)). |

### How RFC 9616 RTT Routing Works Without Clock Synchronization

Per [RFC 9616](https://www.rfc-editor.org/info/rfc9616/) ([revision history](https://datatracker.ietf.org/doc/rfc9616/history/)), each Babel speaker piggybacks 32-bit microsecond timestamps (modulo $2^{32}$, `CLOCK_MONOTONIC`-safe across reboots) inside `Hello` (1 timestamp) and `IHU` (2 timestamps) TLVs using Timestamp Sub-TLV Type `3`. When node `A` sends `Hello(t1)` received by `B` at `t1'`, and `B` later sends `Hello(t2') + IHU(t1, t1')` received by `A` at `t2`, node `A` computes:

$$	ext{RTT} = (t_2 - t_1) - (t_2' - t_1') \pmod{2^{32}}$$

Because differences are computed solely within each node's own clock, **no NTP/PTP clock synchronization is required**, and each neighbor entry only stores two extra 32-bit timestamps (`Origin Timestamp` and `Receive Timestamp`). By design, RFC 9616 applies heavy smoothing and hysteresis so RTT fluctuations take seconds to minutes to trigger path switches—preventing route-flap oscillations on fixed or overlay links, at the cost of slower reaction on rapidly moving links.

## 2025–2026 Implementations (`babeld 1.14`, BIRD, FRR, `sbabeld`)

- **`jech/babeld` (`v1.14`, June 20, 2026)** ([GitHub](https://github.com/jech/babeld), [CHANGES](https://github.com/jech/babeld/blob/master/CHANGES)): MIT-licensed reference implementation. `babeld 1.14` introduced a behavioral regression test suite, `router-id` matching in install filters, and submodule fixes; subsequent late-2026 commits added explicit rejection of IPv4-mapped IPv6 prefixes. Key `1.13`/`1.13.1` capabilities remain central for overlays: per-interface `probe-mtu` (auto-discarding mismatched-MTU tunnels), `v4viav6` (`RFC 9229`), log-time source table lookups, incremental kernel route installation, and ETX wireless metrics.
- **`jech/sbabeld`** ([GitHub](https://github.com/jech/sbabeld)): Minimal stub-only speaker for constrained edge hosts that only originate local routes without transiting mesh traffic.
- **BIRD** ([BIRD Documentation](https://bird.network.cz/?get_doc&v=20&f=prog-5.html)): Complete independent reimplementation supporting `RFC 8966`, `RFC 8967`, `RFC 9079`, `RFC 9229`, and RTT metrics—preferred when a single daemon must speak both BGP and Babel on Linux/homelab routers.
- **FRR** ([Babel overview](<https://en.wikipedia.org/wiki/Babel_(protocol)>)): Integrated Babel daemon (`babeld`) for FRRouting stacks (note: historically lags `jech/babeld` and BIRD on newer extensions like `RFC 9616` RTT and `RFC 9079` source-specific routing).

## Design Trade-Offs, Failure Modes & Cross-Platform Implications

### Failure Modes & Operational Guardrails

1. **MTU Blackholes on Tunnels**: Running Babel over WireGuard or nested overlays without `probe-mtu` (in `babeld 1.13.1+`) can establish neighbor adjacencies with small Hello packets while silently blackholing full-size data frames.
2. **RTT Oscillation vs. Sluggish Failover**: Aggressive RTT-to-metric slopes cause path flapping under load; `RFC 9616`'s conservative damping prevents oscillation but means sudden congestion spikes take seconds to minutes to reroute.
3. **Unauthenticated Link-Local Multicast**: On shared L2 segments or multi-tenant bridges, leaving `RFC 8967`/`9467` MAC authentication disabled allows rogue neighbors to inject low-metric routes.
4. **Cross-Platform / Wasm / Android**: Babel is an OS routing-table daemon (Linux netlink / BSD routing sockets) rather than a browser/Wasm protocol. On Android, non-root apps cannot install kernel routes directly and instead rely on userspace `VpnService` overlays (e.g., [ThreeFold Mycelium](./threefold-mycelium-06-to-0710-babel-ipv6-400-overlay-private-psk-vsock-message-bus-and-socks5-vs-yggdrasil-iroh-tailscale-nebula-2026.md) or [Iroh](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)).

## Comparison Against Sibling Mesh & Overlay Protocols

| Protocol                                                                                                                                                                            | Layer                        | Metric / Path Selection                 | Auth / Encryption                                             | Best Fit in `developing-today/code`                                                                                           |
| :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------- | :-------------------------------------- | :------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------- |
| **Babel (`RFC 8966`–`9647`)**                                                                                                                                                       | L3 IPv4/IPv6                 | ETX + `RFC 9616` RTT + hop cost         | `RFC 8967`/`9467` MAC, `RFC 8968` DTLS, or WireGuard underlay | Multi-site homelab & `fleet` WireGuard/LAN L3 meshes needing RTT-aware failover and `v4-via-v6` without a central coordinator |
| **[B.A.T.M.A.N.-adv](./batman-adv-2025-1-to-2026-4-linux-kernel-l2-mesh-routing-ogm2-elp-cve-2026-46208-jumbo-frames-and-vs-babel-80211s-yggdrasil-for-homelab-and-fleet-2026.md)** | L2 Ethernet (kernel)         | OGM2 throughput + ELP                   | None built-in (relies on L2/WPA/WireGuard)                    | Seamless L2 roaming/bridging on local wireless/homelab clusters                                                               |
| **[ThreeFold Mycelium](./threefold-mycelium-06-to-0710-babel-ipv6-400-overlay-private-psk-vsock-message-bus-and-socks5-vs-yggdrasil-iroh-tailscale-nebula-2026.md)**                | L3 IPv6 (`400::/7`) overlay  | Babel-derived overlay routing           | End-to-end encrypted overlay keys                             | Turnkey self-organizing IPv6 overlay with built-in encryption                                                                 |
| **[Yggdrasil](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)**                                                                                | L3 IPv6 (`0200::/7`) overlay | Ironwood spanning-tree + greedy         | Native E2EE per-key addressing                                | Global self-addressing IPv6 overlay without prefix administration                                                             |
| **[Tailscale / Headscale](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)**                      | L3 WireGuard overlay         | Direct NAT traversal + DERP/Peer Relays | Noise/WireGuard + OIDC/ACLs                                   | Zero-config NAT-traversed team/device access with centralized ACLs                                                            |
| **[Reticulum](./reticulum-rns-15-to-162-and-lxmf-132-dec-2026-sqlite-storage-universal-network-stamps-memory-rework-and-wire-spec-interop-2026.md)**                                | Cryptographic packet mesh    | Announce-based path table (500B MTU)    | Mandatory E2EE cryptographic identities                       | Off-grid / LoRa / high-latency delay-tolerant messaging                                                                       |

### Concrete Relevance to `developing-today/code`

1. **Decentralized Multi-Site WireGuard Underlay for `fleet` & Homelab**: Pair point-to-point WireGuard (or GotaTun) tunnels between homelab Threadripper nodes and cloud VPSs with **BIRD** or **`babeld 1.14`** using `RFC 9616` RTT metrics, `probe-mtu`, and `RFC 9229` `v4-via-v6` so traffic automatically fails over around ISP or tunnel brownouts without Tailscale/Headscale control-plane SPOFs.
2. **Source-Specific Multihoming (`RFC 9079`)**: Use Babel's source-specific routing on dual-WAN homelab routers to route traffic out the matching ISP prefix without complex manual policy-routing tables.
3. **Mandatory `RFC 8967`/`9467` MAC Auth on Shared Segments**: Enforce BLAKE2s/HMAC authentication on any LAN or bridge interface running Babel alongside `babeld 1.14`'s `router-id` install filters.

## Related Research Catalog Entries

- [B.A.T.M.A.N.-adv 2025.1 to 2026.4: Linux Kernel L2 Mesh Routing vs. Babel, 802.11s & Yggdrasil](./batman-adv-2025-1-to-2026-4-linux-kernel-l2-mesh-routing-ogm2-elp-cve-2026-46208-jumbo-frames-and-vs-babel-80211s-yggdrasil-for-homelab-and-fleet-2026.md)
- [ThreeFold Mycelium 0.6 to 0.7.10: Babel IPv6 Overlay vs. Yggdrasil, Iroh, Tailscale & Nebula](./threefold-mycelium-06-to-0710-babel-ipv6-400-overlay-private-psk-vsock-message-bus-and-socks5-vs-yggdrasil-iroh-tailscale-nebula-2026.md)
- [Yggdrasil 0.5.15: Ironwood IPv6 Mesh Routing, QUIC SNI & Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
- [Tailscale 1.90 to 1.104: Peer Relays GA, DERP, tsnet vs. Headscale 0.30 & Iroh Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
- [Mullvad GotaTun & Rosenpass: Rust Userspace WireGuard, DAITA & PQ PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
- [Reticulum RNS 1.5–1.6.2 & LXMF 1.3.2: Delay-Tolerant Cryptographic Mesh](./reticulum-rns-15-to-162-and-lxmf-132-dec-2026-sqlite-storage-universal-network-stamps-memory-rework-and-wire-spec-interop-2026.md)

## Sources

- [IETF Datatracker — Babel Routing Protocol WG (RFCs 8965–9647)](https://datatracker.ietf.org/group/babel/)
- [IANA — Babel Routing Protocol Registries](https://www.iana.org/assignments/babel)
- [RFC 9616 — Delay-Based Metric Extension for the Babel Routing Protocol](https://www.rfc-editor.org/info/rfc9616/)
- [IETF Datatracker — RFC 9616 Revision History](https://datatracker.ietf.org/doc/rfc9616/history/)
- [IETF Datatracker — `draft-eastlake-manet-babel-wi-fi-00` (July 2026)](https://datatracker.ietf.org/doc/draft-eastlake-manet-babel-wi-fi/)
- [IETF 114 MANET Slides — Babel: Recent Developments (Juliusz Chroboczek)](https://datatracker.ietf.org/meeting/114/materials/slides-114-manet-babel-recent-developments-00)
- [`jech/babeld` — Reference Babel Routing Daemon (GitHub)](https://github.com/jech/babeld)
- [`jech/babeld` CHANGES (`babeld-1.14`, June 20, 2026)](https://github.com/jech/babeld/blob/master/CHANGES)
- [`jech/sbabeld` — Stub-Only Babel Implementation (GitHub)](https://github.com/jech/sbabeld)
- [The BIRD Internet Routing Daemon — Babel Protocol Documentation](https://bird.network.cz/?get_doc&v=20&f=prog-5.html)
- [Wikipedia — Babel (protocol)](<https://en.wikipedia.org/wiki/Babel_(protocol)>)
