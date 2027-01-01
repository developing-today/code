# `tun-rs` (`2.x`, 2025–2026) — Cross-Platform Rust TUN/TAP Driver, Linux `IFF_VNET_HDR` TSO/GRO Offload, Linux 7.3 Backpressure & Android `VpnService` FD Wrapping for Iroh Tunnels, `id`, and `fleet`

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Status**: Completed (`2026-12-31`)
- **Refresh Cadence**: Quarterly (next refresh: `2027-03-31`)
- **Tracking**: `Refs #20785`
- **Primary Targets**: `id` (Android `VpnService` / desktop Iroh overlay tunnels), `fleet` (Talos Linux `7.3` nodes & homelab P2P mesh VPNs), and `super` (cross-platform Rust networking)

---

## 1. Executive Summary

Building a cross-platform P2P mesh VPN or Layer-3/Layer-2 overlay tunnel in Rust (such as Iroh-backed `Rayfish`, `TunTun`, or custom `id`/`fleet` tunnels) historically meant stitching together incompatible platform crates (`tun` on Linux/macOS, `wintun` on Windows, bespoke JNI `ParcelFileDescriptor` wrappers on Android, and third-party kexts for macOS TAP). **`tun-rs`** (`tun-rs/tun-rs`, `2.x` series through late 2026) consolidates this entire virtual-interface layer into a single, production-tested Rust crate with both synchronous and asynchronous (`tokio`, `async-io`) APIs ([tun-rs/tun-rs](https://github.com/tun-rs/tun-rs), [docs.rs/tun-rs](https://docs.rs/tun-rs)):

1. **4x async throughput jump via Linux TSO/GSO + GRO offload**: On upstream `tun-benchmark2` Linux benchmarks (i7-13700K, 32 GB DDR5), enabling `offload(true)` with `recv_multiple()` / `send_multiple()` lifts async throughput from **`8.84 Gbps`** (no offload) to **`35.7 Gbps`** (`64.9%` CPU, `7.4 MB` RSS, `0` retransmissions), while concurrent sync + offload peaks at **`70.6 Gbps`**—**2.3x** Go's peak (`30.1 Gbps`, `39.5 MB` RSS).
2. **Linux `7.3+` qdisc backpressure (`backpressure(true)`)**: `tun-rs` exposes optional Linux qdisc backpressure (requiring Linux `7.3` or later), aligning directly with **Talos Linux `v1.15.0`** (`Linux 7.3.10`) for smoother tail latency under bursty P2P overlay traffic.
3. **Kext-free macOS TAP (`feth` pairs) + embedded Windows `Wintun`**: `tun-rs 2.2.0+` added native macOS Layer-2 TAP via `feth` interface pairs + BPF (zero third-party kernel extensions, [Rust Users Forum](https://users.rust-lang.org/t/tun-rs-2-2-0-released-tap-mode-support-for-macos-via-feth/130326)) and strips macOS's 4-byte `utun` packet-information header automatically so all platforms read identical raw IP packets; on Windows, `wintun-embed` bundles the Wintun DLL for `x86`, `x86_64`, and `aarch64` MSVC targets.
4. **First-class Android `VpnService` & iOS `PacketTunnelProvider` FD handoff**: Supports both ownership transfer (`SyncDevice::from_fd(vpnInterface.detachFd())`) and non-owning borrowing (`BorrowedSyncDevice::borrow_raw(fd)`), plus `apple::utun_fd()` bounded descriptor discovery on Apple mobile platforms.

---

## 2. Platform Matrix & Architecture

| Platform          | TUN (Layer 3) Backend                      | TAP (Layer 2) Backend              | Privileges / Setup           | Key `tun-rs` Optimizations                                                                                                                 |
| :---------------- | :----------------------------------------- | :--------------------------------- | :--------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **Linux**         | `/dev/net/tun` (`modprobe tun`)            | `/dev/net/tun` (`IFF_TAP`)         | `root` or `CAP_NET_ADMIN`    | `offload(true)` (TSO/GSO + GRO), `multi_queue(true)` (`try_clone()`), `backpressure(true)` (Linux `7.3+`), `recv_multiple`/`send_multiple` |
| **macOS**         | Native `utunN` (strips 4-byte PI header)   | Native `feth` pair + BPF (no kext) | `root` / Network Extension   | Auto-route creation (`route -n add`), `.persist(true)` optional for `feth` pair                                                            |
| **Windows**       | `Wintun` (`wintun-embed` or `wintun_file`) | `tap-windows`                      | Administrator                | `wintun-embed` (`x86`/`x86_64`/`aarch64` MSVC), `set_dns_servers` / `clear_dns_servers`                                                    |
| **BSD / illumos** | Native `tunN`                              | Platform-specific                  | `root`                       | Auto-routing; FreeBSD ≤12.0 rename fallback                                                                                                |
| **Android**       | `VpnService` external FD                   | N/A                                | User VPN consent (no root)   | `SyncDevice::from_fd(detachFd())` or `BorrowedSyncDevice::borrow_raw(fd)`                                                                  |
| **iOS / tvOS**    | `PacketTunnelProvider` FD                  | N/A                                | NetworkExtension entitlement | `utun_fd` feature (`apple::utun_fd()` bounded discovery, non-owning)                                                                       |

_Sources: [docs.rs/tun-rs](https://docs.rs/tun-rs), [tun-rs/tun-rs README](https://github.com/tun-rs/tun-rs), [crates.io/crates/tun-rs/2.7.3](https://crates.io/crates/tun-rs/2.7.3)._

---

## 3. Linux Offload Mechanics (`IFF_VNET_HDR`, TSO/GSO & GRO)

Standard TUN interfaces process one MTU-sized (~1,400–1,500 byte) packet per `read()`/`write()` syscall, saturating CPU with syscall overhead well below 10 Gbps. `tun-rs` enables Linux `IFF_VNET_HDR` virtio-net software offload:

- **Receive path (`recv_multiple`)**: Allocates a `VIRTIO_NET_HDR_LEN + 65535` scratch buffer plus a batch of `IDEAL_BATCH_SIZE` output slices. A single kernel read delivers a coalesced GSO super-packet (up to 64 KB), which `tun-rs` segments into MTU-sized packets in userspace before handing them to QUIC/WireGuard/Iroh encryption.
- **Transmit path (`send_multiple` + `GROTable`)**: Requires a reusable `GROTable` and at least `VIRTIO_NET_HDR_LEN` bytes of headroom in each packet buffer so inbound overlay packets can be coalesced via software GRO before a single write into the kernel TCP/IP stack.
- **UDP GSO probe**: `dev.udp_gso()` reports runtime kernel support for UDP GSO.
- **Hard constraints**:
  - Linux **forbids** `packet_information(true)` combined with `offload(true)`.
  - Adopted or borrowed Linux file descriptors (`from_fd` / `borrow_raw`) **must** use `IFF_NO_PI` and **must not** have `IFF_VNET_HDR` set—if you need offload on Linux, create the device via `DeviceBuilder`.

---

## 4. Benchmarks (`tun-benchmark2`, Linux i7-13700K / 32 GB DDR5)

Upstream benchmark measurements comparing `tun-rs` modes against a Go TUN + offload baseline ([tun-rs/tun-rs](https://github.com/tun-rs/tun-rs)):

| Configuration                              | Throughput      | CPU Usage | Memory (RSS) | Retransmissions  |
| :----------------------------------------- | :-------------- | :-------- | :----------- | :--------------- |
| **`tun-rs` Sync + Offload + Concurrent**   | **`70.6 Gbps`** | `124%`    | —            | Non-zero (burst) |
| **`tun-rs` Async (no channel) + Offload**  | **`35.7 Gbps`** | `64.9%`   | **`7.4 MB`** | `0`              |
| **`tun-rs` Async + Offload + `BytesPool`** | **`31.4 Gbps`** | `93.0%`   | `16.0 MB`    | `0`              |
| **Go + Offload + `BytesPool`**             | `30.1 Gbps`     | `101.6%`  | `39.5 MB`    | `0`              |
| **`tun-rs` Sync + Offload + Channel**      | `29.5 Gbps`     | `90.4%`   | `14.9 MB`    | `0`              |
| **`tun-rs` Async (no offload)**            | `8.84 Gbps`     | `87.6%`   | `3.7 MB`     | `0`              |

_Note: These are single-host synthetic loopback benchmarks; real-world Iroh/QUIC VPN throughput will be bounded by AEAD cipher throughput (`ChaCha20-Poly1305` / `AES-GCM`), QUIC datagram MTU (RFC 9221), and WAN path loss. Still, keeping TUN overhead at `7.4 MB` RSS and `64.9%` CPU at `35.7 Gbps` ensures the virtual NIC is never the bottleneck._

---

## 5. Failure Modes, Safety & Operational Gotchas

1. **`unsafe` FFI & FD ownership invariants**: `tun-rs` uses `unsafe` for Unix FD manipulation, Windows/BSD FFI, and zero-copy buffer slicing. On Android, forgetting `detachFd()` before calling `SyncDevice::from_fd(fd)` causes a double-close between Java's `ParcelFileDescriptor` finalizer and Rust's `Drop` (use `BorrowedSyncDevice::borrow_raw(fd)` if Kotlin/Java retains ownership, or `detachFd()` when transferring ownership to Rust).
2. **Blocking loops on Android main thread**: Android `VpnService` receive loops must run on a dedicated background thread (or Tokio runtime worker), never the UI thread; on synchronous blocking loops, enable the `interruptible` feature (`InterruptEvent` + `recv_intr` / `recv_intr_timeout`) so VPN teardown wakes cleanly without deadlocking the thread.
3. **macOS TAP multi-FD caveat**: Because macOS TAP pairs two `feth` interfaces (one for IP config, one accessed via BPF for packet I/O), `AsRawFd` / `IntoRawFd` semantics differ from single-FD Linux TAP; avoid assuming a single FD represents both control and data plane on macOS.
4. **Async wrapping mutates FD blocking mode**: Wrapping an adopted descriptor into an async device sets `O_NONBLOCK` on the underlying FD—important if any host code shares the descriptor.
5. **Privilege & container constraints**: On Kubernetes/Talos pods, creating a TUN device requires `CAP_NET_ADMIN` and `/dev/net/tun` device access (not available in unprivileged pods; use userspace `smoltcp` / `netstack` or `tsnet`-style sockets when unprivileged operation is mandatory).

---

## 6. Concrete Relevance & Recommendations for `developing-today/code`

1. **Standardize on `tun-rs 2.x` for any native Iroh L3/L2 tunnel (`id`, `fleet`, homelab)**:
   - Pair `tun-rs` (`features = ["async"]` on Tokio, `offload(true)` + `recv_multiple`/`send_multiple` on Linux, `backpressure(true)` on Talos Linux `7.3+` nodes) with `iroh` QUIC datagrams (RFC 9221) / `noq` so desktop, homelab, and Android share one Rust data-plane crate.
   - Use **`Async (no channel) + Offload`** (`35.7 Gbps`, `7.4 MB` RSS, `0` retransmissions) as the default Linux profile rather than dual-thread sync unless saturating 40+ GbE links.
2. **Android (`id` mobile client)**:
   - Pass `vpnInterface.detachFd()` across UniFFI (`iroh-ffi`) into `tun_rs::SyncDevice::from_fd(fd)` (or `AsyncDevice` on Tokio) on a background thread, and pair with `interruptible` (`InterruptEvent`) for instant teardown when `VpnService.onRevoke()` fires.
3. **Keep unprivileged userspace fallback (`smoltcp` / `iroh-h3`) for non-root pods & Wasm**:
   - `tun-rs` cannot run in Wasm/browsers or unprivileged pods without `CAP_NET_ADMIN`; reserve `tun-rs` for host/daemon/mobile VPN modes and keep app-level Iroh ALPN protocols (`iroh-blobs`, `iroh-gossip`, `iroh-h3`) as the default zero-privilege transport.

---

## 7. Related Catalog Articles

- [Iroh P2P Mesh VPNs & Tunnels (`Rayfish`, `TunTun`, `Pigeons`, RFC 9221 QUIC Datagrams vs. Tailscale, NetBird & Yggdrasil)](./iroh-p2p-mesh-vpns-and-tunnels-2026-rayfish-tuntun-pigeons-quic-datagrams-rfc9221-vs-tailscale-tsnet-netbird-and-yggdrasil-for-id-fleet-and-homelab-2026.md)
- [Iroh 1.5–1.7 Post-Quantum (`X25519MLKEM768`), Relay v3 & `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh FFI UniFFI Bindings (`v1` to `v2`) — Kotlin Android, Swift, Python & Node.js for `id`](./iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md)
- [IETF QUIC NAT Traversal (`n0` draft-01, Dec 2026) & QUIC Address Discovery](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)
- [HTTP/3 MASQUE (RFC 9298 / RFC 9484) QUIC Proxy vs. Iroh Relays](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- [Hickory DNS (`0.26.0`–`0.26.4`, Dec 2026) — DoQ, DoH3, Android DNS & DNSSEC Hardening](./hickory-dns-0260-to-0264-dec-2026-doq-doh3-rfc9539-android-dns-cloudflare-h3-grease-and-dnssec-cve-hardening-for-iroh-id-and-fleet-2026.md)

---

## 8. Primary Citations

1. `tun-rs` Project — [`tun-rs/tun-rs` GitHub Repository (README, `tun-benchmark2` Benchmarks, Platform Guides)](https://github.com/tun-rs/tun-rs)
2. Docs.rs — [`tun_rs` API Documentation (`DeviceBuilder`, `recv_multiple`, `GROTable`, `backpressure(true)` Linux 7.3+, `wintun-embed`, `BorrowedSyncDevice`)](https://docs.rs/tun-rs)
3. Crates.io — [`tun-rs` `2.7.3` Crate Manifest & Android `VpnService` Example](https://crates.io/crates/tun-rs/2.7.3)
4. Rust Users Forum — [Tun-rs `2.2.0` Released: TAP Mode Support for macOS via `feth` (June 4, 2025)](https://users.rust-lang.org/t/tun-rs-2-2-0-released-tap-mode-support-for-macos-via-feth/130326)
5. Docs.rs — [`tunnel-lattice-backend-tunrs` `0.6.0` (Oct 2026, real-world `tun-rs 2.x` consumer)](https://docs.rs/tunnel-lattice-backend-tunrs)
