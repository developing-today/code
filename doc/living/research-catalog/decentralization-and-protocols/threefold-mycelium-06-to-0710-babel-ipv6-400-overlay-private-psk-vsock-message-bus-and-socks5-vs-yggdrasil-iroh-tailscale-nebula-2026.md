# ThreeFold Mycelium (v0.6.x–v0.7.10, 2025–2026): Rust Babel-Based E2E-Encrypted `400::/7` IPv6 Overlay, Private PSK Networks, `vsock` Hypervisor Peering, Topic Message Bus & SOCKS5 Proxy vs. Yggdrasil, Iroh, Tailscale, Nebula & Reticulum for `id`, `fleet` & Homelab

- **Status**: Living research catalog entry (Lane 2 — Decentralization & Protocols, Batch `b246`)
- **Last verified**: 2027-01-01
- **Tracking issue**: `Refs #20785`
- **Primary repository**: [`threefoldtech/mycelium`](https://github.com/threefoldtech/mycelium) (Apache-2.0, Rust workspace at `v0.7.10`)
- **Related catalog entries**:
  - [Yggdrasil 0.5.15 & Ironwood IPv6 Mesh Routing](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
  - [Iroh P2P Mesh VPNs & Tunnels (`rayfish`, `tuntun`, `pigeons`)](./iroh-p2p-mesh-vpns-and-tunnels-2026-rayfish-tuntun-pigeons-quic-datagrams-rfc9221-vs-tailscale-tsnet-netbird-and-yggdrasil-for-id-fleet-and-homelab-2026.md)
  - [Tailscale 1.90–1.104, Headscale 0.30 & Iroh Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
  - [Slack Nebula 1.9.7–1.12.0, TUN/UDP Offloads & PQ ML-KEM](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)
  - [Reticulum RNS 1.5–1.6.2 & LXMF 1.3.2](./reticulum-rns-15-to-162-and-lxmf-132-dec-2026-sqlite-storage-universal-network-stamps-memory-rework-and-wire-spec-interop-2026.md)
  - [`tun-rs` 2.x Cross-Platform Rust TUN/TAP & Android `VpnService`](./tun-rs-2x-cross-platform-rust-tun-tap-linux-tso-gro-offload-linux-73-backpressure-and-android-vpnservice-for-iroh-tunnels-id-and-fleet-2026.md)

## Executive Summary

**ThreeFold Mycelium** ([`threefoldtech/mycelium`](https://github.com/threefoldtech/mycelium), maintained by TF-Tech NV under **Apache-2.0**) is a Rust end-to-end encrypted IPv6 overlay network that assigns every node a cryptographically derived address inside **`400::/7`** and routes packets using a **Babel-inspired**, locality-aware distance-vector protocol rather than a DHT spanning tree. ThreeFold built Mycelium specifically to replace Yggdrasil on the ThreeFold Grid after encountering tree-routing stretch and scalability limits in Yggdrasil's earlier DHT/spanning-tree architecture ([ThreeFold Forum announcement](https://forum.threefold.io/t/introducing-mycelium/4082)).

Through 2025–2026, Mycelium matured to **`v0.7.10`** as a multi-crate Rust workspace (`mycelium`, `myceliumd`, `myceliumd-common`, `myceliumd-private`, `mycelium-api`, `mycelium-cli`, `mycelium-metrics`, `mycelium-tun`, `mobile`) with four features that make it unusually interesting for **`fleet`**, **`id`**, and **homelab** architectures:

1. **Private PSK overlays (`myceliumd-private`)**: Isolated meshes gated by network name + pre-shared key (PSK), avoiding global public-mesh exposure while keeping self-certifying `400::/7` addressing.
2. **Linux `vsock` hypervisor peering**: Guest VMs can peer directly with a host Mycelium daemon over `AF_VSOCK` without needing a virtual NIC or L2 bridge, giving air-gapped or minimal microVMs encrypted mesh reachability.
3. **TUN-less mode + embedded reliable topic message bus**: Nodes can drop local L3 TUN traffic while still routing and exposing a deadline-bounded, chunked, topic-routed message bus over HTTP (`localhost:8989`) whose frames are multiplexed inside the same E2E-encrypted stream as L3 packets.
4. **Built-in SOCKS5 proxy + first-class NixOS / Clan packaging**: Local TCP-to-remote-overlay SOCKS5 forwarding (`docs/proxy.md`) plus an official NixOS Clan module ([`clan.lol` 26.05 `mycelium` service](https://clan.lol/docs/26.05/services/official/mycelium)) and Android/iOS/desktop Flutter + UniFFI clients ([`threefoldtech/myceliumflut`](https://github.com/threefoldtech/myceliumflut/releases)).

**Bottom-line fit for `developing-today/code`**: Do **not** replace **Iroh** as the primary P2P transport for `id` (Iroh's QUIC hole punching, ALPN multiplexing, and app-native `NodeId` streams remain a cleaner fit than a Babel IPv6 L3 overlay). However, Mycelium is a strong candidate to evaluate for **homelab / `fleet` VM-to-host `vsock` peering**, **private PSK IPv6 L3 meshes** where lowest-latency physical routing matters more than Yggdrasil's spanning-tree global reachability, and **TUN-less daemon-to-daemon reliable messaging** on constrained or unprivileged hosts.

## Workspace & Release Evolution (2025–2026)

Mycelium is organized as a Cargo workspace (default branch renamed from `master` to `main` in 2026) with companion documentation ([`threefoldtech/mycelium_guide`](https://github.com/threefoldtech/mycelium_guide)) and mobile/desktop wrappers:

| Component / Artifact                      | Version / State (2025–2026)                       | Role & Verified Details                                                                                                                                                                                                                                                                 |
| ----------------------------------------- | ------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Core workspace (`threefoldtech/mycelium`) | `v0.7.10` (mid-2026)                              | `mycelium` library, `myceliumd`, `myceliumd-common`, `myceliumd-private`, `mycelium-api`, `mycelium-cli`, `mycelium-metrics`, `mycelium-tun`, `mobile`                                                                                                                                  |
| `mycelium-tun` & Android IPC              | `v0.7.x` (2026)                                   | Unified regular Linux TUN code path for Android; AIDL setup directly from `mycelium` lib in `Cargo.toml`                                                                                                                                                                                |
| `myceliumflut` (Flutter + UniFFI client)  | `v0.13.1` (Nov 2025) / Play Store update Feb 2026 | Android target SDK 35, 16 KB Android page-size support (`#165`), iOS/macOS/Windows wake & terminate handlers, peer status UI ([releases](https://github.com/threefoldtech/myceliumflut/releases), [Google Play](https://play.google.com/store/apps/details?id=tech.threefold.mycelium)) |
| Nix / Clan packaging                      | `flake.nix` + Clan `26.05`                        | Upstream `flake.nix` / `default.nix` / `shell.nix` (legacy Darwin flake inputs removed in 2026) plus official Clan `mycelium` service (`addHostedPublicNodes`, `openFirewall`)                                                                                                          |
| Containerization                          | `Dockerfile` + `compose.yml`                      | Official Rust base image build and GHCR hosting                                                                                                                                                                                                                                         |

## Architecture & Protocol Mechanics

### 1. Cryptographic Identity & `400::/7` Addressing

- **Key pair**: Each node generates an **x25519** key pair; the 32-byte raw binary private key defaults to `priv_key.bin` in the working directory (overridable with `-k`).
- **Address derivation**: The node's IPv6 address inside **`400::/7`** is derived from its public key (`mycelium inspect --json` prints both public key and derived address, generating a key if absent).
- **End-to-end encryption**: Pairwise traffic between two nodes uses a shared secret derived from both nodes' x25519 key pairs. Because every communicating pair derives a distinct secret bound to the cryptographic addresses, intermediate forwarding nodes can route packets without inspecting payloads and cannot spoof a destination's address without possessing its private key.

### 2. Babel-Inspired Locality-Aware Routing & Transports

- **Why not a spanning tree**: Yggdrasil's earlier DHT/spanning-tree routing routed along the shortest path in the logical tree, which could diverge sharply from physical network latency. Mycelium adapts core principles of the **Babel** distance-vector routing protocol so packets follow the **lowest-latency (shortest physical) path**, supports multiple paths to a destination, and automatically reroutes when a physical link drops ([ThreeFold Manual](https://manual.grid.tf/labs/documentation/system_administrators/mycelium_toc/overview/)).
- **Transports**: Supports **TCP** and **QUIC** peering (default port `9651` across ThreeFold's 10 hosted public nodes in DE, BE, FI, US-EAST, US-WEST, SG, and IND over dual-stack IPv4/IPv6). **QUIC NAT hole punching** for direct P2P traversal behind home NATs is documented as work-in-progress; until hole punching is complete and battle-tested, NATted nodes rely on peering with reachable public or friend nodes.
- **Configuration locations**: `--config-file` or OS defaults:
  - Linux: `$HOME/.config/mycelium.toml`
  - macOS: `$HOME/Library/Application Support/ThreeFold Tech/Mycelium/mycelium.toml`
  - Windows: `%APPDATA%/ThreeFold Tech/Mycelium/mycelium.toml`

### 3. Private PSK Networks (`myceliumd-private`)

For deployments that should never join the global public `400::/7` mesh, Mycelium supports **private networks** gated by a **network name** and a **pre-shared key (PSK)**. Nodes without the matching network name and PSK cannot peer or exchange routes, providing a clean boundary for internal homelab or `fleet` clusters while retaining zero-config cryptographic IPv6 addressing.

### 4. Linux `vsock` Hypervisor Peering

On Linux, Mycelium can peer over **`vsock`**, connecting a VM guest directly to a Mycelium daemon on the hypervisor host without configuring any guest network interface or host bridge. This is directly applicable to sandboxed build VMs, microVMs, or XCP-ng/KVM workloads where guest-to-host networking should remain strictly decoupled from L2 LANs.

### 5. TUN-less Mode, Topic Message Bus & HTTP API

- **TUN-less operation**: Running without a TUN device causes the node to drop incoming L3 traffic addressed to itself while still participating in route exchange, forwarding transit packets, and exposing the message subsystem. This eliminates root/`CAP_NET_ADMIN` or `VpnService` requirements when an app only needs reliable E2E-encrypted messaging.
- **Reliable deadline-bounded messaging**: Payloads are treated as opaque byte blocks, split into chunks, and retransmitted (TCP-style) until delivery succeeds or a per-message **deadline** expires.
- **Traffic-analysis parity with L3**: Message chunks travel inside the **same encrypted data stream** as L3 IPv6 packets, so intermediate forwarders cannot distinguish L3 traffic from message-bus frames.
- **Topics & REST API**: Messages support **topics** with configurable whitelisted subnets and socket forwarding paths. Applications interact with the bus via the local HTTP REST API (default `localhost:8989`, configurable via `--api-addr`, OpenAPI spec in `docs/`).
- **Security boundary**: Because the HTTP API signs/sends messages using the node's identity (and is slated to expose admin controls), binding `--api-addr` to anything beyond loopback or an authenticated local Unix/firewall boundary is a critical privilege-escalation risk.

### 6. Built-in SOCKS5 Proxy

Mycelium can bind a local TCP listener and forward traffic to a remote SOCKS5 server running on another overlay peer ([`docs/proxy.md`](https://github.com/threefoldtech/mycelium/blob/main/docs/proxy.md)), enabling selective per-application exit routing or remote-LAN reachability without modifying host routing tables.

## Comparison Against Cataloged Overlay & P2P Transports

| Dimension              | ThreeFold Mycelium (`v0.7.10`)                 | Yggdrasil (`0.5.15` / Ironwood)         | Iroh + `tuntun`/`rayfish`                  | Tailscale (`1.90–1.104`) / Headscale          | Slack Nebula (`1.9.7–1.12.0`)            | Reticulum (`RNS 1.6.2` / `LXMF`)        |
| ---------------------- | ---------------------------------------------- | --------------------------------------- | ------------------------------------------ | --------------------------------------------- | ---------------------------------------- | --------------------------------------- |
| **Language / License** | Rust / Apache-2.0                              | Go / LGPL-3.0                           | Rust / MIT + Apache-2.0                    | Go / BSD-3-Clause (client)                    | Go / MIT                                 | Python (Rust ports) / Reticulum License |
| **Overlay layer**      | L3 IPv6 (`400::/7`) + topic msg bus + SOCKS5   | L3 IPv6 (`200::/7`)                     | L4 QUIC streams/datagrams (+ optional TUN) | L3 WireGuard IPv4/IPv6 + `tsnet`              | L3 UDP/Noise IPv4/IPv6                   | Delay-tolerant L3/L4 custom stack       |
| **Routing model**      | Babel-inspired distance-vector (latency-aware) | Spanning tree + DHT (Ironwood)          | Direct QUIC + relay fallback (DERP-like)   | Direct WireGuard + DERP / Peer Relays         | Lighthouse discovery + direct P2P        | Announce/path tables over radio/IP      |
| **NAT traversal**      | Peer-assisted; QUIC hole punching WIP          | Peer-assisted (TCP/TLS/QUIC)            | Mature QUIC hole punching + relays         | Mature ICE/STUN/DERP + Peer Relays            | Mature UDP hole punching via lighthouses | Link-agnostic (LoRa/serial/TCP/UDP)     |
| **Private isolation**  | `myceliumd-private` (network name + PSK)       | Peer allowlists / isolated peer graph   | App-level `NodeId` allowlists / ALPNs      | Tailnet ACLs / grants (central control plane) | X.509-style CA certs + firewall groups   | Private shared-key / IFAC interfaces    |
| **Unique edge**        | Linux `vsock` peering + TUN-less msg bus       | Zero-config global public mesh maturity | Zero-TUN embedded Rust streams (`id`)      | Turnkey enterprise UX + SSO + `tsnet`         | FIPS 140-3 + Dec 2026 PQ ML-KEM          | Ultra-low-bandwidth / off-grid links    |

## Failure Modes, Operational Risks & Limitations

1. **NAT hole punching maturity**: Unlike Iroh, Tailscale, and Nebula, Mycelium's QUIC hole punching is still marked in progress. Home/mobile nodes behind symmetric or CGNAT firewalls will hairpin through public or friend peers, adding latency and single-peer bandwidth bottlenecks unless you run your own public relay peers.
2. **Babel routing-table scaling vs. global churn**: Distance-vector routing gives better physical latency than spanning-tree routing on regional/medium meshes, but planetary-scale route churn requires careful hold-down, metric smoothing, and memory-bound validation before trusting it at tens of thousands of volatile nodes.
3. **Unauthenticated local HTTP API (`localhost:8989`)**: Any local process or SSRF vector able to reach `localhost:8989` can emit messages under the node's cryptographic identity and (as admin endpoints expand) alter routing/proxy behavior. Always isolate `--api-addr` or run dedicated per-tenant namespaces.
4. **No post-quantum hybrid KEX yet**: Unlike Slack Nebula's Dec 2026 ML-KEM work, Mycelium's documented identity and pairwise encryption remain classical x25519.
5. **`400::/7` IANA allocation caution**: `400::/7` lies outside IANA's current Global Unicast (`2000::/3`) and Unique Local (`fc00::/7`) allocations (similar to Yggdrasil's `200::/7`). Corporate firewalls, strict IPv6 stacks, or future IANA assignments can conflict if leaked outside the TUN interface.

## Actionable Recommendations for `developing-today/code`

- **`id` (keep Iroh primary; watch `mycelium-tun` Android patterns)**: Keep Iroh as `id`'s primary transport because `id` needs mature QUIC NAT traversal and embedded app-level streams rather than a global L3 IPv6 overlay. Mine `mycelium-tun` + `mobile` (`AIDL` + unified Linux TUN on Android + `myceliumflut` 16 KB page-size fixes) as a reference when hardening `id`'s Android `VpnService` / `tun-rs` bridge.
- **`fleet` & homelab VM isolation (`vsock` + `myceliumd-private`)**: Prototype a private PSK Mycelium overlay (`myceliumd-private`) using **Linux `vsock` peering** between homelab hypervisor hosts and isolated guest VMs (e.g., NixOS / Clan guests), avoiding L2 bridge sprawl while keeping E2E-encrypted IPv6 reachability.
- **NixOS Clan integration**: Because Clan `26.05` already ships an official `mycelium` service (`clanServices/mycelium/default.nix`), homelab NixOS experiments can stand up a private test mesh with minimal Nix boilerplate and compare latency against Yggdrasil and Tailscale/Headscale.
- **TUN-less reliable message bus benchmark**: Evaluate Mycelium's TUN-less deadline-bounded topic bus against NATS/Iroh for simple unprivileged node-to-node control messages where a brokerless E2E-encrypted pipe is desired.

## Primary Sources

- [`threefoldtech/mycelium` GitHub repository (`v0.7.10`, Apache-2.0)](https://github.com/threefoldtech/mycelium)
- [`threefoldtech/mycelium/blob/main/docs/proxy.md` (SOCKS5 proxy docs)](https://github.com/threefoldtech/mycelium/blob/main/docs/proxy.md)
- [`threefoldtech/mycelium_guide` (Mycelium user guide)](https://github.com/threefoldtech/mycelium_guide)
- [`threefoldtech/myceliumflut` Releases (`v0.13.1`, Android SDK 35 & 16 KB page support)](https://github.com/threefoldtech/myceliumflut/releases)
- [Mycelium Network on Google Play (updated Feb 10, 2026)](https://play.google.com/store/apps/details?id=tech.threefold.mycelium)
- [ThreeFold Manual — Mycelium Overview](https://manual.grid.tf/labs/documentation/system_administrators/mycelium_toc/overview/)
- [ThreeFold Forum — Introducing: Mycelium (Yggdrasil comparison & Babel rationale)](https://forum.threefold.io/t/introducing-mycelium/4082)
- [Clan 26.05 Official `mycelium` NixOS Service Documentation](https://clan.lol/docs/26.05/services/official/mycelium)
- [`threefoldtech/zos_rmb` (ThreeFold ecosystem stack context)](https://github.com/threefoldtech/zos_rmb)
