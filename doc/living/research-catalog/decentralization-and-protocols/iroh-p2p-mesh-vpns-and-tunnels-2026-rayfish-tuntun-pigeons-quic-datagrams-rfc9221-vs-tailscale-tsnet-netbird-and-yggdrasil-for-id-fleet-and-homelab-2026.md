# Iroh P2P Mesh VPNs & Tunnels (2026): `Rayfish`, `TunTun`, and `Pigeons` (`QUIC Datagrams` `RFC 9221` + `TUN`) vs. `Tailscale`/`tsnet`, `NetBird`, and `Yggdrasil` for `id`, `Fleet`, and Homelab

- **Category**: Decentralization & Protocols (`decentralization-and-protocols`, Research Library Lane 2)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane2-b210-v1`
- **Refs**: `#20785`

---

## Executive Summary

Across **2026**, a distinct wave of Rust-native remote-access tools and Layer-3 mesh VPNs emerged directly on top of **`iroh`** (`noq` QUIC + TLS 1.3 raw public keys + NAT hole punching + encrypted relay fallback), positioned by `n0-computer` itself as an architectural alternative to WireGuard/Tailscale control planes ([Iroh as a VPN Alternative](https://www.iroh.computer/solutions/vpn)). Three concrete 2026 projects define the design space:

1. **`Rayfish`** ([`rayfish/rayfish`](https://github.com/rayfish/rayfish), `MPL-2.0`, `v0.5.16` on [FreeBSD FreshPorts](https://www.freshports.org/net/rayfish/), actively developed through December 29, 2026): A **zero-control-server** P2P mesh VPN deriving stable IPv6 addresses from cryptographic identities with DHT peer discovery, Magic DNS (`alice.gaming.ray`), local per-device firewall rules, keyless mesh SSH, exit nodes, rootless Linux HTTP/TCP proxy mode, and explicit `cgroup v2`/`nftables` coexistence with `tailscaled.service`. _Explicitly pre-1.0 and un-audited._
2. **`TunTun`** ([`orielhaim/TunTun`](https://www.reddit.com/r/SideProject/comments/1ur13ps/open_source_alternative_to_tailscale/), July 2026; engineering write-up on [DEV Community](https://dev.to/orielhaim/how-i-built-a-mesh-vpn-without-wireguard-ph2)): An open-source self-hosted-control-plane mesh VPN combining **`iroh` + `RFC 9221` QUIC Datagrams + `tun-rs`**, documenting both why unreliable QUIC datagrams are mandatory to prevent TCP-over-TCP meltdown and how TUN syscall batching (`TSO`/`GRO` offload) dominates userspace VPN throughput.
3. **`Pigeons`** ([`n0-computer/pigeons`](https://github.com/n0-computer/pigeons), Rust crate `iroh-pigeons`, `v0.2.4` released November 18, 2026 on [GitHub Releases](https://github.com/n0-computer/pigeons/releases)): A first-party `n0-computer` **zero-TUN SSH `ProxyCommand` tunnel** (`pigeons roost` / `pigeons fly --stdio`) with `systemd`/`launchd`/Windows SCM service management, keeping standard SSH authentication end-to-end without installing a system VPN interface.

For `developing-today/code`, **`id`**, **`Fleet`**, and Drew's **homelab**, the key takeaway is architectural separation: **embed `iroh` directly inside `id` and `Fleet` application protocols** (skipping L3 TUN overhead entirely), use **Tailscale/Headscale or NetBird** where production-audited L3 infrastructure VPNs are required today, and treat **`Pigeons`** as a lightweight zero-VPN SSH rescue/access pattern while tracking **`Rayfish`** as it matures toward an audited `1.0`.

---

## 1. Architecture Comparison: Zero-TUN App Connectivity vs. Iroh L3 Mesh VPNs

| Project / Approach                      | Transport & Tunnel Layer                                         | Control Plane & Discovery                                   | Addressing & Naming                         | Platform Support (`Dec 2026`)                                         | Maturity & Audit Status               |
| :-------------------------------------- | :--------------------------------------------------------------- | :---------------------------------------------------------- | :------------------------------------------ | :-------------------------------------------------------------------- | :------------------------------------ |
| **Embedded `iroh` (`id` / `Fleet`)**    | Native QUIC streams & datagrams (no TUN)                         | App-defined pairing + Pkarr/DHT/DNS + relays                | Ed25519 `EndpointId` (dial by public key)   | Rust core + first-party Kotlin/Swift UniFFI, Linux/macOS/Windows/Wasm | Production `iroh 1.x` (`n0-computer`) |
| **`Pigeons` (`iroh-pigeons` `v0.2.4`)** | QUIC stream via SSH `ProxyCommand` (`--stdio`, no TUN)           | None; dial by `EndpointId` (`.ssh/pigeons_ed25519`)         | `~/.ssh/config` `Host` aliases              | Linux (`systemd`), macOS (`launchd`), Windows (SCM), Rust crate       | Active `0.2.x` (`n0-computer`)        |
| **`Rayfish` (`v0.5.16+`, `MPL-2.0`)**   | `iroh` + OS TUN (`Wintun` on Windows) or rootless HTTP/TCP proxy | **Zero control server**; DHT discovery + invites/fleet keys | Identity-derived IPv6 + Magic DNS (`*.ray`) | Linux, macOS, Windows (MSI `LocalSystem`), Android, FreeBSD           | **Experimental, pre-1.0, un-audited** |
| **`TunTun` (Jul 2026)**                 | `iroh` + **`RFC 9221` QUIC Datagrams** + `tun-rs`                | Self-hosted open-source control plane + dashboard           | Internal IPv4 (`10.7.x.x`)                  | Linux/macOS/Windows (`tun-rs`)                                        | Early / experimental prototype        |
| **`Tailscale` / `Headscale` / `tsnet`** | WireGuard (Noise over UDP) + DERP relays                         | Central coordination server (SaaS or Headscale)             | `100.64.0.0/10` CGNAT + MagicDNS            | All desktop, mobile, servers, Go `tsnet` / `libtailscale`             | Production-hardened, audited          |
| **`NetBird` (`0.65`–`0.85`)**           | WireGuard + native ML-KEM PQ + Pion ICE relays                   | Self-hosted combined control/management server              | Private mesh IPv4 + DNS                     | Linux, macOS, Windows, Android, iOS                                   | Production-hardened                   |
| **`Yggdrasil` (`0.5.15`)**              | Ironwood spanning-tree + source routing over TCP/TLS/QUIC        | Fully decentralized (no control server)                     | Cryptographic `200::/7` IPv6                | Linux, macOS, Windows, Android, BSD                                   | Mature decentralized IPv6 overlay     |

_Verification note_: Facts on `Rayfish`, `TunTun`, and `Pigeons` are verified directly from [`github.com/rayfish/rayfish`](https://github.com/rayfish/rayfish), [FreeBSD FreshPorts `net/rayfish`](https://www.freshports.org/net/rayfish/), [`github.com/n0-computer/pigeons`](https://github.com/n0-computer/pigeons), [`n0-computer/pigeons` releases](https://github.com/n0-computer/pigeons/releases), [`iroh.computer/solutions/vpn`](https://www.iroh.computer/solutions/vpn), and `TunTun`'s engineering write-up on [DEV Community](https://dev.to/orielhaim/how-i-built-a-mesh-vpn-without-wireguard-ph2).

---

## 2. Deep Dive: Transport Mechanics, QUIC Datagrams & Performance Bottlenecks

### 2.1 Why L3 VPNs Over Iroh Must Use QUIC Datagrams (`RFC 9221`), Not Streams

When tunneling arbitrary IP packets across a TUN interface over QUIC, reliable QUIC streams trigger classic **TCP-over-TCP meltdown**: packet loss causes _both_ the inner guest TCP stack and the outer QUIC congestion controller to retransmit and back off simultaneously, collapsing throughput ([DEV Community: How I Built a Mesh VPN Without WireGuard](https://dev.to/orielhaim/how-i-built-a-mesh-vpn-without-wireguard-ph2)). `TunTun` explicitly switches L3 packet transport to unreliable **QUIC Datagrams (`RFC 9221`)** so inner TCP handles its own loss recovery—mirroring WireGuard's UDP encapsulation while inheriting Iroh's TLS 1.3 authentication, NAT traversal, multipath QUIC, and relay fallback.

### 2.2 The Userspace TUN Syscall Bottleneck (`read()`/`sendmsg()` vs. TSO/GRO)

A naive userspace VPN performs one `read()` from the TUN device and one `sendmsg()` to a UDP socket per packet—roughly **830,000 packets/second** at `10 Gbps`—spending more CPU in kernel/user context switches than in ChaCha20/AES-GCM encryption ([`TunTun` analysis](https://www.reddit.com/r/coding/comments/1ur1bvg/open_source_alternative_to_tailscale/)). Tailscale's `wireguard-go` reached `12.4 Gbps` on an `i5-12400` by pairing Linux TUN **TSO/GRO** coalescing (one `read()` per ~44 packets) with `sendmmsg()` batching. `tun-rs` exposes TUN offload support (~4x throughput improvement when enabled), meaning the syscall bottleneck is shared across WireGuard and QUIC userspace VPNs, _though_ QUIC/TLS 1.3 retains higher per-packet header and state-machine overhead than WireGuard's minimal Noise Protocol framing.

### 2.3 Operational Engineering in `Rayfish` & `Pigeons`

- **Tailscale coexistence (`Rayfish` on Linux)**: On `cgroup v2` hosts, `Rayfish` uses `nftables` or `ip6tables` cgroup matching to block marked UDP packets from `tailscaled.service` to Rayfish mesh addresses—restoring rules after service restarts and clearing them on standby—preventing recursive tunnel-in-tunnel routing loops when both meshes run side by side ([`rayfish/rayfish`](https://github.com/rayfish/rayfish)).
- **Rootless Linux fallback (`Rayfish`)**: When TUN creation or root privileges are unavailable (e.g., locked-down CI runners or containers), `Rayfish` exposes authenticated HTTP/`CONNECT` and local TCP port-forwarding (`--forward 8080=peer.network.ray:80`) over mesh IPv6, sacrificing UDP, exit nodes, and automatic OS routing.
- **Zero-TUN SSH (`Pigeons`)**: `pigeons add` injects `ProxyCommand pigeons fly --stdio` into `~/.ssh/config`. Because `pigeons` proxies raw byte streams directly to `sshd` (`localhost:22` or `--ssh-port`), there is no TUN adapter, no kernel routing table mutation, and no elevated privileges required on the client—only a warning that **anyone holding the Endpoint ID can reach the listening SSH port**, so standard SSH key/certificate auth remains the sole security gate ([`n0-computer/pigeons`](https://github.com/n0-computer/pigeons)).

---

## 3. Failure Modes, Security Boundaries & Trade-Offs

1. **Un-Audited Pre-1.0 Cryptography/ACL Risk (`Rayfish` & `TunTun`)**: `Rayfish` candidly warns users not to rely on it for critical systems until an independent security audit occurs. Local per-device firewall enforcement and DHT-based membership revocation also lack the battle-tested centralized audit logs and instantaneous key revocation of Tailscale/Headscale or NetBird.
2. **Relay Privacy & Telemetry Exposure**: In `Pigeons`, opt-in telemetry (`telemetry_enabled = true`, persisted across user config and machine-wide `/etc/pigeons/config.toml` or `C:\ProgramData\pigeons\config.toml`) reports 1-minute Iroh endpoint counters over an Iroh connection, exposing the sending `EndpointId` to `iroh-services` ([`n0-computer/pigeons`](https://github.com/n0-computer/pigeons)). Self-hosted deployments should disable telemetry explicitly and run private `iroh-relay` nodes.
3. **WireGuard vs. QUIC Overhead for Bulk Infrastructure Traffic**: For high-throughput homelab storage replication (DRBD/LINSTOR) or cluster-wide Kubernetes pod networking, kernel WireGuard (or GRO/TSO-batched `wireguard-go`) still outperforms QUIC-datagram userspace tunnels in CPU efficiency and predictability.
4. **Windows Service Ownership (`Wintun`)**: Unlike Linux rootless proxy mode, `Rayfish` on Windows has no daemonless mode—its MSI installs a `LocalSystem` service that owns the `Wintun` adapter while the GUI/tray/CLI act as IPC clients ([`rayfish/rayfish`](https://github.com/rayfish/rayfish)).

---

## 4. Cross-Platform, Wasm & Android Implications

- **Android (`id` mobile app)**: `iroh` embeds directly into Android apps as a pure Rust core with first-party Kotlin UniFFI bindings—**without** requesting Android's exclusive `VpnService` slot (which conflicts with any user-installed Tailscale/WireGuard/privacy VPN). By contrast, `tsnet` embeds a full Go runtime (`libtailscale` C bridge), and L3 VPN apps like `Rayfish` on Android must claim `VpnService`.
- **Browser / Wasm**: L3 TUN devices do not exist in browsers. Application-level `iroh` (over WebTransport/relay) works in Wasm without an OS VPN, whereas `Rayfish`/`TunTun` TUN meshes cannot run inside browser sandboxes.
- **Desktop & Homelab Servers**: `Rayfish`'s native desktop UI (no WebView2 dependency on Windows) and FreeBSD port (`net/rayfish`) plus `Pigeons`' `systemd`/`launchd`/SCM service wrappers make lightweight ad-hoc access across heterogeneous homelab nodes straightforward.

---

## 5. Concrete Relevance & Actionable Recommendations for `developing-today/code`

1. **Keep `id` Native-Iroh (Never Wrap `id` Sync in a TUN VPN)**: `iroh.computer/solutions/vpn` validates `id`'s core design—embedding `iroh` directly avoids Android `VpnService` conflicts, Go-runtime bloat (`tsnet`), and userspace TUN syscall overhead while preserving app-controlled pairing and authorization.
2. **Adopt `Pigeons` (`iroh-pigeons`) Pattern for Out-of-Band Homelab / Fleet SSH Rescue**: Running a dedicated `pigeons roost` (with telemetry disabled and SSH public-key-only `sshd`) on homelab/edge nodes provides a zero-control-plane, NAT-traversing SSH fallback independent of Tailscale/Headscale coordination outages.
3. **Keep Tailscale/Headscale or NetBird for Production L3 Fleet Meshes (Revisit `Rayfish` Post-Audit)**: Do not replace production L3 mesh VPNs with `Rayfish` or `TunTun` until `Rayfish` reaches an audited `1.0` and benchmarks GRO/TSO `tun-rs` offload against `wireguard-go`.
4. **If `Fleet` Ever Tunnels L3 Packets Over `iroh`, Mandate `RFC 9221` Datagrams + Offload**: Never tunnel TCP-bearing IP packets over reliable QUIC streams; require `RFC 9221` datagrams and `tun-rs` offload/batching from day one.

---

## 6. Newly Queued Related Items (Lane 2 Follow-Ups)

- **`synadia-io/nex` `v0.5.0` (Sep 2026) — NATS Execution Engine**: Auction-based distributed workload scheduling, `UPDATE`/`RESTART` workload verbs, credential-rotation resilience, and embedded vs. remote Nexlets vs. Nomad/Kubernetes for `Fleet`.
- **`tun-rs` Cross-Platform Rust TUN & TSO/GRO Offload Benchmarks**: Evaluating `tun-rs` offload flags (`4x` throughput claim) across Linux, macOS, Windows `Wintun`, and Android `VpnService` for Rust networking tools.
- **`n0-computer/dumbpipe` & `iroh-roq` vs. `iroh-pigeons`**: Comparing lightweight single-purpose Iroh CLI utilities for ad-hoc TCP/stdio/media piping in developer and homelab workflows.

---

## 7. Primary Citations & Sibling Cross-Links

### Primary External Sources

- [Iroh as a VPN Alternative (`iroh.computer/solutions/vpn`)](https://www.iroh.computer/solutions/vpn)
- [`rayfish/rayfish` — Peer-to-Peer Mesh VPN over Iroh (GitHub, Dec 29, 2026)](https://github.com/rayfish/rayfish)
- [FreeBSD FreshPorts: `net/rayfish` (`0.5.16`, `MPL-2.0`)](https://www.freshports.org/net/rayfish/)
- [`n0-computer/pigeons` — Iroh SSH `ProxyCommand` Tunnel (GitHub)](https://github.com/n0-computer/pigeons) & [`n0-computer/pigeons` Releases (`v0.2.4`, Nov 18, 2026)](https://github.com/n0-computer/pigeons/releases)
- [DEV Community: _How I Built a Mesh VPN Without WireGuard_ (`orielhaim/TunTun`, Jul 2026)](https://dev.to/orielhaim/how-i-built-a-mesh-vpn-without-wireguard-ph2) & [Reddit `r/coding` Technical Discussion](https://www.reddit.com/r/coding/comments/1ur1bvg/open_source_alternative_to_tailscale/)
- [`n0-computer/iroh` Core Repository (GitHub)](https://github.com/n0-computer/iroh)

### Sibling Cross-Links (`doc/living/research-catalog/decentralization-and-protocols/`)

- [`Tailscale 1.90`–`1.104` (2025–2026): Peer Relays GA, DERP, `tsnet`, and `TS-2026-013` vs. `Headscale 0.30` and Iroh Relays](./tailscale-190-to-1104-2025-2026-peer-relays-ga-derp-tsnet-ts-2026-013-vs-headscale-030-and-iroh-relays-for-fleet-and-id-2026.md)
- [`NetBird 0.65`–`0.85` (2025–2026): Combined Server, Native ML-KEM PQ, `CVE-2026-115576`, and Pion ICE Relay vs. Tailscale/Headscale](./netbird-065-to-085-2025-2026-combined-server-native-ml-kem-pq-cve-2026-115576-reverse-proxy-and-pion-ice-relay-vs-tailscale-headscale-and-nebula-for-fleet-2026.md)
- [`Yggdrasil 0.5.15`: Ironwood IPv6 Mesh Routing, QUIC SNI, and Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
- [`Iroh 1.5`–`1.7`: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`Iroh 1.3+` on Tiny Embedded Devices (`ESP32-S3`/`C5`/`C6` & `RP2350`) and `noq` `1.46 MiB` mTLS-QUIC Interop](./iroh-13-embedded-esp32-c6-s3-rp2350-and-noq-146mib-mtls-quic-interop-2026-for-id-fleet-and-homelab-2026.md)
- [HTTP/3 MASQUE (`RFC 9298` / `RFC 9484`) QUIC Proxy vs. Iroh Relays](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
