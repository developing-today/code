# `smoltcp` `0.13.0`–`0.14.0` (2025–2026) — Rust `no_std` Userspace TCP/IP Stack, TSO, RFC-Compliant CUBIC/Reno, `pause_synack`, and Rootless Overlay Tunneling for Iroh, `gotatun`, `libkrun`, ESP32, and `id`

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Semi-annual (next refresh: `2027-06-30`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `id` / `Fleet` (unprivileged rootless TCP/UDP-over-Iroh/QUIC and `gotatun` WireGuard tunneling without `CAP_NET_ADMIN` or Android `VpnService`), `Launchpad` (userspace microVM networking in `libkrun`), Homelab (bare-metal `no_std` networking on 3-ESP32 Raft ATX controllers)

---

## 1. Executive Summary

**`smoltcp`** ([`smoltcp-rs/smoltcp`](https://github.com/smoltcp-rs/smoltcp), **`0BSD` license**, `4,756` stars, `13.36M+` crates.io downloads) is Rust's flagship standalone, event-driven, **`no_std`**, zero-heap-allocation TCP/IP stack. Originally built for bare-metal microcontrollers and real-time embedded systems, `smoltcp` has quietly become the **de facto userspace networking engine** across modern Rust infrastructure: it powers rootless microVM networking (`libkrun`), unprivileged WireGuard tunnels (`wireguard-netstack` atop `gotatun`, `onetun` atop `boringtun`, `mitmproxy --mode wireguard`), and bare-metal `embassy-net` firmware ([`docs.rs/smoltcp`](https://docs.rs/crate/smoltcp/latest); [`wireguard-netstack`](https://docs.rs/wireguard-netstack); [`onetun`](https://github.com/aramperes/onetun)).

Two major 2026 releases—**`v0.13.0` (March 20, 2026)** and **`v0.14.0` (August 7 / August 17, 2026)**—markedly closed the gap between embedded-grade and high-throughput userspace overlay networking:

- **`v0.13.0`**: Migrated to **Rust Edition 2024** (`MSRV 1.91`, `heapless v0.9`), added **IPv6 SLAAC** (`slaac` feature), **TCP zero-window probes** (`#1026`), **RFC 6298 retransmit backoff** (`#1023`), **`pause_synack`** (`#1063`, letting userspace proxies withhold `SYN|ACK` until an upstream tunnel connects), **`any_ip`** (`#1119`, enabling transparent catch-all proxy/VPN routing), and eager egress draining on `poll()` (`#1059`).
- **`v0.14.0`**: Added **TCP Segmentation Offload (TSO)** at the `phy` layer (`#1148`), redesigned the congestion-control API (`#1154`) with **RFC-compliant Reno (`#1156`) and CUBIC (`#1157`)**, improved fast retransmit (`#1155`), added a single-pass zero-allocation `TcpOptionSummary` parser (`#1194`), exposed the optimized **RFC 1071 Internet checksum** module publicly (`#1172`, `#1176`), implemented `core::error::Error` (`#1175`), and upgraded `defmt` to `v1` ([`smoltcp/CHANGELOG.md`](https://github.com/smoltcp-rs/smoltcp/blob/main/CHANGELOG.md); [`smoltcp` Releases](https://github.com/smoltcp-rs/smoltcp/releases)).

---

## 2. Architecture, Protocol Surface & Configuration Model

`smoltcp` separates the network stack into three cleanly decoupled layers—`phy` (packet RX/TX tokens over Ethernet II, raw IP, or IEEE 802.15.4), `wire` (zero-copy packet parsers/emitters), and `iface`/`socket` (explicitly polled `Interface` + `SocketSet` state machines with caller-owned static or heap buffers):

| Layer / Feature      | Supported in `smoltcp 0.14.0`                                                                                                                                                                                    | Explicit Non-Goals / Gaps                                                                                                        |
| :------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------- |
| **Mediums (`phy`)**  | Ethernet II (ARP, gratuitous ARP, 1-min cache, 1/s rate limit), **IP** (ideal for TUN/WireGuard/QUIC datagrams), IEEE 802.15.4 data frames, **TSO** (`#1148`)                                                    | No `802.3` frames, no `802.1Q` VLAN tags, no jumbo frames                                                                        |
| **IP & Routing**     | IPv4, IPv6 (`core::net` types, hop-by-hop headers, **SLAAC**, RFC 6724 source selection, multicast), CIDR route table (or `iface_max_route_count-0`), `any_ip` transparent mode, `6LoWPAN` (RFC 6282 / RFC 4944) | Uncompressed IPv6 extension headers in 6LoWPAN not supported; IPv6 packets requiring fragmentation are dropped per RFC           |
| **TCP**              | Server/client sockets, MSS negotiation, window scaling, out-of-order reassembly (4 or 32 gaps), keep-alive, zero-window probes, RFC 6298 RTO, **RFC-compliant Reno & CUBIC**, `pause_synack`                     | No BBR, no SACK/ECN/L4S, no MPTCP; single-threaded poll model (external sync required for multi-core)                            |
| **UDP / ICMP / Aux** | UDP (IPv4/IPv6, mandatory checksums), ICMPv4/ICMPv6 (opt-out `no-auto-icmp-echo-reply`), Raw sockets (unfiltered mode), DHCPv4, DNS client                                                                       | No full mDNS responder built in; no TLS (layered above via `rustls` or `embedded-tls`)                                           |
| **Memory & Config**  | Zero-heap (`no_std` + `managed` / `heapless 0.9`); compile-time sizing via Cargo features (`iface-max-addr-count-3`) or `SMOLTCP_*` build env vars in `.cargo/config.toml`                                       | Buffer/peer caps are fixed at compile time (e.g., `onetun` notes default 7 peers/protocol unless raised in `.cargo/config.toml`) |

_Sources: [`smoltcp` on docs.rs](https://docs.rs/crate/smoltcp/latest), [`smoltcp/CHANGELOG.md`](https://github.com/smoltcp-rs/smoltcp/blob/main/CHANGELOG.md), [`onetun` README](https://github.com/aramperes/onetun)._

### Why `smoltcp` Dominates Rootless Userspace Tunneling

In kernel VPNs (WireGuard, Tailscale), routing IP packets requires `CAP_NET_ADMIN` / `root` to create a `TUN` device (or Android's single-slot `VpnService`). By placing `smoltcp` (`Medium::Ip`) directly inside the application process:

1. Encrypted IP packets arrive from **`gotatun`** (WireGuard), **Iroh QUIC datagrams**, or a **`libkrun`** virtio-net ring.
2. `smoltcp` terminates the virtual L3/L4 TCP/UDP state machine in userspace (`any_ip` + `pause_synack` so local clients don't receive `SYN|ACK` before the remote peer is reachable).
3. The host app simply copies payload bytes to/from standard unprivileged local TCP/UDP sockets (`127.0.0.1:...`)—requiring **zero root privileges, zero kernel modules, and zero OS routing-table changes**.

---

## 3. Performance, Failure Modes & Trade-Offs

- **Throughput**: Against the Linux kernel TCP stack over loopback, `smoltcp` achieves **`~Gbps`** throughput (`docs.rs/smoltcp`), and `0.14.0`'s **TSO (`#1148`)**, **single-pass TCP option parsing (`#1194`)**, **optimized RFC 1071 checksums (`#1176`)**, and **eager `poll()` egress draining (`#1059`)** significantly cut per-packet CPU overhead on high-rate userspace tunnels.
- **TCP-over-TCP / Double-Congestion Hazard**: When tunneling `smoltcp` TCP streams inside a reliable transport (like QUIC streams), nested congestion control can amplify tail latency under loss. For Iroh/QUIC overlays, carry `smoltcp` IP packets over **unreliable QUIC datagrams** (so `smoltcp`'s own RFC-compliant CUBIC/Reno handles loss end-to-end) rather than reliable streams.
- **Compile-Time Table Exhaustion**: Because `smoltcp` avoids dynamic allocation by default, hitting `iface-max-addr-count`, `iface-max-route-count`, or TCP out-of-order reassembly gap limits (`4` or `32` gaps) silently drops packets or rejects new peers. High-fanout `Fleet` proxies must tune `SMOLTCP_*` constants explicitly in `.cargo/config.toml` and size per-socket RX/TX ring buffers to match BDP (`bandwidth × RTT`).
- **Single-Threaded Poll Loop**: `Interface::poll()` takes `&mut self` and is not lock-free multi-core; high-connection-count servers typically shard one `smoltcp` `Interface` per Tokio worker or per peer tunnel.

---

## 4. Cross-Platform, Wasm & Android Implications

- **Android (Bypassing the Single `VpnService` Slot)**: Android allows only one active `VpnService` system-wide. Embedding `smoltcp` + `gotatun` (or Iroh QUIC datagrams) inside an Android app lets `id` reach private mesh services without taking over the user's global VPN slot or triggering VPN permission prompts.
- **Wasm / Browser**: Because `smoltcp` is `no_std` and pure Rust (`0BSD`), it compiles cleanly to `wasm32-unknown-unknown`—enabling browser-side virtual TCP/IP stacks over WebTransport/WebRTC/Iroh relay datagrams.
- **Bare-Metal ESP32 / Microcontrollers**: `smoltcp 0.14.0` (`defmt 1`, `heapless 0.9`, `no_std`, `6LoWPAN`, IPv6 SLAAC) is the direct engine behind `embassy-net` on ESP32 and ARM Cortex-M targets.

---

## 5. Concrete Relevance to Our Projects (`id`, `Fleet`, `Launchpad`, Homelab)

1. **`id` & `Fleet` Unprivileged Mesh Proxying**: Pair `smoltcp 0.14.0` (`Medium::Ip`, `any_ip`, `pause_synack`, RFC CUBIC) with **`gotatun`** (WireGuard) or **Iroh QUIC datagrams** to give unprivileged Kubernetes pods, developer laptops, and Android builds rootless access to private Fleet services without `CAP_NET_ADMIN` or `VpnService`.
2. **Homelab 3-ESP32 Raft ATX Controllers**: Standardize on `smoltcp 0.14.0` (via `embassy-net`) for deterministic, zero-heap IPv4/IPv6 SLAAC networking on the ESP32 nodes, leveraging `0.13.0+`'s RFC 6298 retransmit backoff and zero-window probes to prevent stalled Raft RPC connections on noisy LANs.
3. **`Launchpad` MicroVMs (`libkrun`)**: `libkrun`'s rootless networking already relies on `smoltcp`; tracking `smoltcp 0.14.0`'s TSO and RFC CUBIC upgrades directly informs guest-to-host throughput ceilings for rootless Launchpad sandboxes.

---

## 6. Verification Status & Epistemic Boundaries

- **Verified Facts**: `smoltcp 0.14.0` (`2026-08-07` changelog / `2026-08-17` crates.io publish), `0.13.0` (`2026-03-20`), `0BSD` license, `MSRV 1.91`, Rust Edition 2024, `4,756` stars / `13.36M+` downloads, TSO (`#1148`), RFC Reno (`#1156`) & CUBIC (`#1157`), `TcpOptionSummary` (`#1194`), `pause_synack` (`#1063`), `any_ip` (`#1119`), IPv6 SLAAC (`#1039`), zero-window probes (`#1026`), `wireguard-netstack` (`gotatun` + `smoltcp`), and `onetun` (`boringtun` + `smoltcp`) are all verified directly from primary GitHub changelogs, `docs.rs`, and repository READMEs.
- **Open Gaps / Future Refresh**: Benchmark `smoltcp 0.14.0` with TSO enabled over Iroh QUIC datagrams vs. `gotatun` userspace WireGuard on 1 Gbps+ links, and evaluate BDP buffer sizing formulas (`SMOLTCP_*`) for high-RTT WAN tunnels.

---

## 7. Cross-References & Primary Citations

### Related Research Library Articles

- [Mullvad `gotatun` `0.1`–`0.1.03` & Rosenpass `0.2.3` (2025–2026): Rust Userspace WireGuard](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
- [IETF BBRv3 & L4S (RFC 9330–9332) and Rust QUIC Congestion Control](./ietf-bbrv3-draft-ccwg-bbr-07-and-l4s-rfc9330-to-9332-2025-2026-quic-ecn-dualpi2-residential-field-studies-and-rust-quic-congestion-control-for-id-fleet-and-roc-arcade-2026.md)
- [HTTP/3 MASQUE (RFC 9298 / RFC 9484) QUIC Proxy vs. Iroh Relays (2026)](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- [IETF QUIC NAT Traversal (`n0` Draft-01, Dec 2026), QUIC Address Discovery & Multipath qlog](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
- [`irpc` 1.0 (Nov 2026): Postcard-over-QUIC & ESP32 Adoption for `id` and `Fleet`](./irpc-10-nov-2026-stable-postcard-over-quic-wire-format-zero-overhead-in-process-channels-structured-rpcsenderror-and-iroh-blobs-0105-esp32-adoption-for-id-and-fleet-2026.md)
- [NIST SP 800-232 Ascon (2025–2026): Lightweight AEAD/Hash for ESP32, Wasm & `id`](./nist-sp-800-232-ascon-2025-2026-lightweight-aead128-hash256-xof128-cxof128-v12-incompatibility-rustcrypto-esp32-wasm-and-vs-blake3-chacha20-for-id-and-fleet-2026.md)

### Primary External Sources

- [`smoltcp-rs/smoltcp` (GitHub repository — design goals, mediums, TCP/UDP/IPv6 feature matrix)](https://github.com/smoltcp-rs/smoltcp)
- [`smoltcp-rs/smoltcp/CHANGELOG.md` (`0.13.0` & `0.14.0`, Mar–Aug 2026)](https://github.com/smoltcp-rs/smoltcp/blob/main/CHANGELOG.md)
- [`smoltcp-rs/smoltcp` Releases (`v0.13.0` & `v0.14.0`)](https://github.com/smoltcp-rs/smoltcp/releases)
- [`smoltcp 0.14.0` on docs.rs (Configuration, Cargo features & `SMOLTCP_*` env vars)](https://docs.rs/crate/smoltcp/latest)
- [`wireguard-netstack` on docs.rs (`gotatun` + `smoltcp` userspace WireGuard stack)](https://docs.rs/wireguard-netstack)
- [`aramperes/onetun` (GitHub — rootless `smoltcp` + `boringtun` WireGuard port forwarder)](https://github.com/aramperes/onetun)
- [`mitmproxy`: WireGuard transparent mode (`smoltcp` + `boringtun` + Tokio)](https://www.mitmproxy.org/posts/wireguard-mode/)
