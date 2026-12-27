# `Mullvad GotaTun` (`v0.1.0`–`v0.10.3`) & `Rosenpass` (`v0.2.3`, 2025–2026): Rust Userspace WireGuard, DAITA v3, `aws-lc-rs`, 2026 Security Hardening, and Post-Quantum PSK Rotation

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch**: `research-library-lane2-b090-v1`
- **Date**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`mullvad/gotatun` Changelog (`v0.1.0` Nov 2025 – `v0.10.3` Nov 2026)](https://github.com/mullvad/gotatun/blob/main/CHANGELOG.md)
  - [`mullvad/mullvadvpn-app` Releases (late 2026 GotaTun `v0.10.3` & `X25519MLKEM768` API TLS)](https://github.com/mullvad/mullvadvpn-app/releases)
  - [Rosenpass Tool Documentation (`rosenpass.eu/docs/rosenpass-tool/`)](https://rosenpass.eu/docs/rosenpass-tool/)
  - [FreeBSD Ports `net/rosenpass` (`v0.2.3`, Aug–Dec 2026)](https://www.freshports.org/net/rosenpass)
  - [Debian Wiki: Rosenpass Setup & WireGuard PSK Verification](https://wiki.debian.org/Rosenpass)

## 1. Executive Summary

Classical WireGuard (`Noise_IK`) remains the gold standard for low-overhead kernel L3 overlays, but two operational gaps dominated the 2025–2026 WireGuard ecosystem: **(1)** replacing `wireguard-go` and unmaintained `BoringTun` on userspace/mobile/obfuscated platforms with a modern, auditable Rust implementation, and **(2)** adding post-quantum confidentiality without breaking WireGuard's strict single-UDP-datagram handshake invariant (`148 B` initiation / `92 B` response, zero fragmentation).

This entry profiles the two flagship Rust projects addressing those halves in 2026:

1. **[`Mullvad GotaTun`](https://github.com/mullvad/gotatun/blob/main/CHANGELOG.md) (`v0.1.0` Nov 6, 2025 -> `v0.10.3` Nov 9, 2026; MSRV Rust `1.95`)**: Mullvad's open-source Rust userspace WireGuard implementation evolved from Cloudflare's `BoringTun v0.6.0` to replace `wireguard-go` across Linux, macOS, Windows, Android, and iOS. Across ten minor releases in 2026, GotaTun adopted `tokio`, switched default AEAD crypto to `aws-lc-rs`, integrated **DAITA v3** (`maybenot` decoy-packet traffic-analysis defense), shipped a Nix flake/devshell, and closed a major wave of real-world WireGuard security and protocol bugs—including live preshared-key (PSK) rotation without tearing down active tunnels (`v0.7.2`).
2. **[`Rosenpass`](https://rosenpass.eu/docs/rosenpass-tool/) (`v0.2.2`–`v0.2.3`, Aug 2026; MIT OR Apache-2.0)**: A Rust post-quantum key-exchange daemon combining **Classic McEliece + Kyber** (currently wrapping C `libsodium` + `liboqs`) that runs out-of-band beside unmodified kernel or userspace WireGuard, rotating a fresh 256-bit WireGuard PSK every ~2 minutes (or writing keys to an `outfile` for arbitrary protocols) using variable colouring (`.secret()`) and memory zeroization.

## 2. `Mullvad GotaTun` Architecture & 2026 Evolution (`v0.1.0` -> `v0.10.3`)

### 2.1 Core Architectural Shifts from `BoringTun v0.6.0`

- **Async & Platform Stack**: Replaced `BoringTun`'s custom event loop with **`tokio`**, dropped legacy FFI bindings, switched logging to `tracing` (`v0.8.0`), and added cooperative **`Device::suspend` / `Device::resume`** (`v0.8.0`) for iOS/mobile power management. Ships with a **Nix flake & devshell** (`v0.1.1`) and optional `mimalloc` / `jemalloc` allocators (`v0.7.0`).
- **Crypto Backend (`v0.6.0`)**: Switched default AEAD backend from `ring` to **`aws-lc-rs`** (keeping `ring` opt-in via `--no-default-features --features ring`; enabling both compiles/links `ring` redundantly while selecting `aws-lc-rs`). Unreleased `main` is splitting out standalone `gotatun-packet` and `gotatun-crypto` crates.
- **Traffic Analysis & Obfuscation**: Integrates **DAITA v3** (`maybenot` decoy-packet state machine, optionally configurable via `daita-uapi`), multihop, `noise::TimerParams` / `PeerMut::dangerously_set_timer_params` (`v0.7.2`/`v0.10.2`) for obfuscation/timing customization (explicitly noted as deviating from strict WireGuard spec), and production use in Mullvad's 2026 desktop/Android clients (improving Shadowsocks/LWO v2 obfuscation and removing Linux `iproute2` dependency for IPv6).
- **Packet & Socket Performance**: Unified dual-stack UDP socket binding (`v0.9.0`), lazy `PacketBufPool::new_lazy` (`v0.9.0`), Linux `recvmmsg`/`sendmmsg` + UDP GRO, Windows `wintun` + `windows-gro`, configurable `SO_SNDBUF`/`SO_RCVBUF` (reverting a forced 7 MB override back to OS defaults in `v0.7.0`), and an enlarged **8192-packet anti-replay window** (up from 1024, matching Linux kernel and `wireguard-go` at ~7 KiB/peer).

### 2.2 Critical 2026 Security & Protocol Correctness Fixes

GotaTun's rapid 2026 hardening cycle provides a concrete checklist of subtle userspace WireGuard failure modes that any Rust tunnel or `Noise_IK` implementation must guard against:

| Version                 | Date            | Security / Protocol Fix                                                                                                                                                                                                                               | Impact                                                                                                                                 |
| ----------------------- | --------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.3.0`**            | Feb 24, 2026    | Randomized all session IDs; enforced 16-byte WireGuard payload padding.                                                                                                                                                                               | Prevents passive observers from inferring peer counts or linking session IDs.                                                          |
| **`v0.4.0`**            | Feb 25, 2026    | Registered `maybenot` `TriggerEvent::TunnelRecv` strictly after decapsulation.                                                                                                                                                                        | Blocks unauthenticated packets from injecting DAITA state-machine events.                                                              |
| **`v0.4.1`**            | Mar 11, 2026    | Forced 64-bit nonce counter on 32-bit targets; replaced global handshake rate limiter with **per-source-IP counters**.                                                                                                                                | Eliminated 32-bit session nonce reuse and stopped single-attacker handshake floods from forcing all legitimate peers into cookie mode. |
| **`v0.6.0`**            | Apr 30, 2026    | Included **source port** in cookie MAC input (previously IP-only).                                                                                                                                                                                    | Restores WireGuard whitepaper DoS isolation when multiple clients share a NAT IP.                                                      |
| **`v0.7.2`**            | Jun 25, 2026    | Enforced `Reject-After-Messages` transport counter limit; fixed Linux `recvmmsg`/GRO oversized-datagram panic DoS; fixed AllowedIPs sub-prefix spoofing across peers; **propagated live PSK updates (`modify_peer`/`update_peer`) into Noise state**. | Prevents AEAD nonce wrap, remote UDP crash, cross-peer IP spoofing, and silent stale-PSK retention during Rosenpass rotation.          |
| **`v0.9.0`–`v0.9.1`**   | Aug 18–27, 2026 | Rejected malformed base64 keys (previously decoded as all-zero keys!); hardened IPv4 IHL/length/fragment reassembly; rejected duplicate peer public keys.                                                                                             | Prevents silent weak/zero-key configuration and IPv4 fragment parser abuse.                                                            |
| **`v0.10.0`–`v0.10.1`** | Oct 14–16, 2026 | Fixed Windows non-GRO `>4096 B` UDP datagram DoS and Linux UDP GRO empty-datagram panic DoS; fixed `/var/run/wireguard/<name>.sock` double-slash UAPI path; surfaced UDP receive errors as fatal device errors.                                       | Closes unauthenticated remote receive-task crashes and silent tunnel wedging.                                                          |
| **`v0.10.3`**           | Nov 9, 2026     | Fixed **TAI64N handshake timestamp base** (`2^62 + 10`, previously `2^62 + 37`, which ran 27s ahead); fixed `AtomicU64` builds on MIPS32.                                                                                                             | Eliminated 27-second replay-rejection blackouts when switching between GotaTun and kernel/`wireguard-go` with the same key.            |

## 3. `Rosenpass` (`v0.2.2`–`v0.2.3`): Out-of-Band Post-Quantum WireGuard PSKs

### 3.1 Protocol Design & Trade-Offs

Because WireGuard's `Noise_IK` handshake must fit inside a single unfragmented UDP datagram, direct KEM replacement inside kernel WireGuard remains a research frontier (Hülsing et al. PQ-WireGuard). [`Rosenpass`](https://rosenpass.eu/docs/rosenpass-tool/) sidesteps kernel modification by running an external Noise-inspired post-quantum key exchange (**Classic McEliece + Kyber**) between peers every **~2 minutes**, injecting the resulting 256-bit output shared key (OSK) into WireGuard's native PSK slot (via `wg` / UAPI) or writing it to an `outfile` with stdout change notifications for non-WireGuard protocols.

- **Security Hygiene**: Uses Rust **variable colouring** (requiring explicit `.secret()` access to sensitive buffers) and zeroes all key material after use. `v0.2.2` patched a responder vulnerability where replaying an `InitConf` message could overwrite/re-emit the OSK; `v0.2.3` (Aug 2026) refreshed dependencies and aligned with FreeBSD base `wg(8)`.
- **Fail-Closed Behavior**: On consecutive handshake failures, Rosenpass injects a fresh random PSK to intentionally disrupt the WireGuard tunnel rather than silently degrading to classical-only security (note: operators must plan around this during network partitions!).
- **Operational & Build Caveats**:
  - **C Dependencies**: Compiling Rosenpass from source still requires `libsodium-dev`, `libclang-dev`, `cmake`, and bundled `liboqs` (not yet pure Rust).
  - **Two-Daemon Overhead & Large Keys**: Classic McEliece public keys are hundreds of kilobytes (exchanged out-of-band as `-public` directories), and running a second UDP daemon adds operational moving parts compared to native hybrid TLS/QUIC (`X25519MLKEM768` in Iroh `v0.95`–`v0.97` or `dimpl` DTLS 1.3).

## 4. Comparative Overlay Positioning for `developing-today/code`

| Stack                                | Layer & Runtime                                              | Post-Quantum Posture (2026)                                                        | Mobile / Cross-Platform                                             | Best Fit in `developing-today/code`                                                                                                         |
| ------------------------------------ | ------------------------------------------------------------ | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **Kernel WireGuard + `Headscale`**   | L3 kernel tunnel + self-hosted DERP/ACLs                     | Classical `Noise_IK` unless paired with Rosenpass PSK sidecar                      | Native Linux/Android/iOS/macOS/Windows                              | Admin mesh & homelab-to-cloud L3 backbone (`fleet`, Threadripper cluster).                                                                  |
| **`Mullvad GotaTun` (`v0.10.3`)**    | Userspace Rust L3 WireGuard (`tokio`, `aws-lc-rs`, DAITA v3) | Classical `Noise_IK` + **live PSK rotation (`v0.7.2+`)** compatible with Rosenpass | Linux, macOS, Windows, Android, iOS (`suspend`/`resume`), Nix flake | Embeddable Rust userspace WireGuard when kernel WG is unavailable (containers, unprivileged hosts, mobile apps, or obfuscated/DAITA links). |
| **`Rosenpass` (`v0.2.3`)**           | Out-of-band Rust PQ PSK daemon (`libsodium`/`liboqs`)        | Hybrid **Classic McEliece + Kyber** (~2-min PSK rotation)                          | Linux/FreeBSD (source build needs `cmake`/`libclang`)               | Optional PQ hardening sidecar for static site-to-site homelab/Fleet WireGuard links where harvest-now-decrypt-later protection is desired.  |
| **Slack `Nebula` (`v1.12.0`)**       | L3 Go overlay with cert-based firewall groups                | Dec 2026 PQ ML-KEM support                                                         | Desktop + mobile                                                    | Certificate-scoped overlay alternative when WireGuard's static peer keys are undesirable.                                                   |
| **`Iroh` (`v0.95`–`v0.97` / `1.x`)** | P2P QUIC streams/datagrams (`noq`/`quinn`)                   | Native **`X25519MLKEM768`** in TLS 1.3                                             | Rust, Android/Swift UniFFI, Wasm                                    | Primary application-layer P2P transport for `id`, `super`, and `launchpad` (zero L3 TUN privileges needed).                                 |

## 5. Actionable Ideas for `developing-today/code`

1. **Unprivileged / Containerized WireGuard in `fleet` via `GotaTun` (`>= v0.10.3`)**: Where `fleet` workloads or developer sandboxes need a WireGuard interface without kernel module privileges (or need Nix-reproducible builds via GotaTun's flake), pin **`gotatun >= 0.10.3`** to inherit the TAI64N timestamp fix, GRO/Windows DoS fixes, AllowedIPs subnet fix, and live PSK propagation.
2. **Audit Custom Noise/UDP Daemons Against GotaTun's 2026 Hardening List**: Reuse GotaTun's concrete 2026 findings as a review checklist for any custom `id` / `fleet` UDP protocols: per-source-IP handshake rate limiting, IP+port cookie MACs, explicit 64-bit nonce counters, rejection of malformed base64 keys, and dynamic/bounded handling of empty or GRO-coalesced UDP datagrams.
3. **Homelab Site-to-Site PQ Pilot (`Rosenpass` + WireGuard)**: Keep `Iroh` (`X25519MLKEM768`) as the default PQ-ready application transport, and reserve `Rosenpass` (`outfile` or `wg` PSK mode) strictly for long-lived homelab/cloud L3 WireGuard trunks where fail-closed 2-minute PSK rotation is acceptable.

## 6. Related Research Catalog Entries

- [`Headscale` 0.29 to 0.30 (2026): Self-Hosted WireGuard Control Plane, DERP, OIDC ACLs, and Migration for Fleet and Homelab (2026)](./headscale-029-to-030-2026-self-hosted-wireguard-control-plane-derp-oidc-acls-and-migration-for-fleet-and-homelab-2026.md)
- [Slack Nebula 1.9.7 to 1.12.0: TUN/UDP Offloads, FIPS 140-3, and Dec 2026 PQ ML-KEM (2026)](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)
- [Noise Protocol (`snow` Rust) and PQNoise ML-KEM (2026)](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
- [Iroh 0.95 to 0.97: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`quinn-rs` / `quinn-proto`: QUIC Transport for Iroh and HTTP/3 (2026)](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
