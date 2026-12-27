# Cloudflare `quiche` `0.30.2` vs. `quinn-rs` for `id` & Cloudflare Edge

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r2` (Deep Research Article)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-02-27`
- **Deep Dive Companion**: [cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
- **Related Program**: Research Library (`#20785`)
- **Related Items**:
  - [Quinn (`quinn-rs`) QUIC & `quinn-proto` Transport for `iroh` & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [AWS `s2n-quic` 1.93 Kani Harnesses vs `quinn-rs` & Cloudflare `quiche`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)
  - [Cloudflare `pingora` 0.9.0 + `quiche` 0.30.2 Rust Edge Proxy for `Fleet` & Homelab](./cloudflare-pingora-090-plus-quiche-0302-rust-edge-proxy-for-fleet-and-homelab-2026.md)
  - [`tokio-quiche` 0.23, `h3i` Qlog Replay & Cooperative Multipath MASQUE](./tokio-quiche-023-h3i-qlog-replay-quiche-h3-bridge-and-anrw26-cooperative-multipath-masque-scheduling-2026.md)
  - [Hyperium `h3` 2025–2026 HTTP/3 QPACK & DoS Gaps vs `quiche`, `neqo` & `wtransport`](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)

## Overview & Decision Summary

Choosing between **Cloudflare `quiche` (`0.30.2`, Dec 2026)** and **`quinn-rs` (`0.11.x` series)** is an architectural fork between **C-FFI/BoringSSL edge parity with integrated HTTP/3** (`quiche`) and **pure-Rust async ergonomics with pluggable TLS and `iroh` ecosystem alignment** (`quinn-rs`) ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases); [quiche vs Quinn Comparison 2026](https://faun.dev/toolbox/quiche-vs-quinn/)). Both are production-grade IETF QUIC v1 implementations with sans-I/O cores (`quiche` natively; `quinn-proto` inside Quinn), but their TLS backends, HTTP/3 layering, build toolchains, and Wasm/mobile portability diverge sharply.

## Architecture & Feature Comparison Matrix

| Dimension | Cloudflare `quiche` (`0.30.2`) | `quinn-rs` (`quinn` / `quinn-proto` / `quinn-udp`) |
| :--- | :--- | :--- |
| **License** | `BSD-2-Clause` | Dual `MIT` / `Apache-2.0` |
| **Core Architecture** | Strict sans-I/O packet/state library + C FFI; async via separate `tokio-quiche` | Layered: `quinn-proto` (sans-I/O) + `quinn-udp` (batched GSO/GRO) + `quinn` (Tokio async) |
| **TLS / Cryptography** | Coupled to BoringSSL (`boring` 5, C/C++ build, post-quantum ML-KEM default) | Pluggable (`rustls` with `ring` or `aws-lc-rs`, or pure-Rust `rustls-rustcrypto` for Wasm) |
| **HTTP/3 & QPACK** | Built-in (`quiche::h3`), battle-tested at Cloudflare edge | Separate ecosystem crate (`h3` / `wtransport`) |
| **Congestion Control** | CUBIC, Reno, BBR + HyStart++ & pacing | CUBIC, NewReno, BBR (pluggable `Controller` trait) |
| **Zero-Copy Datagrams** | `BufFactory` generic zero-copy DATAGRAM APIs (`0.28+`) | `bytes::Bytes` zero-copy slices + `quinn-udp` batched `sendmmsg`/`recvmmsg` |
| **C/C++ Embedding** | First-class C API (`quiche.h`) | Rust-first; no official C FFI |
| **Build & Cross-Compile** | Requires C/C++ compiler + CMake/Perl/Go/bindgen for BoringSSL | Pure Rust (`ring`/`rustls`) or light C (`aws-lc-rs`); trivial Nix/Android/Wasm builds |

## Evolution & Hardening (`quiche` `0.28`–`0.30.2` vs. `quinn-rs` `0.11.x`)

### Cloudflare `quiche` `0.28`–`0.30.2` Milestones

- **Zero-Copy Datagrams & MSRV**: Introduced `BufFactory`-backed zero-copy DATAGRAM buffer ownership and raised MSRV to Rust 1.88, removing hot-path allocations for MASQUE and media relays ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases); [quiche 0.30.1 on Docs.rs](https://docs.rs/crate/quiche/latest/source/src/lib.rs)).
- **BoringSSL 5 & Post-Quantum Initial Flights**: Upgraded to `boring` 5 with post-quantum key agreement enabled by default; because ML-KEM `ClientHello` payloads exceed a single 1200-byte QUIC Initial packet, multi-packet Initial reassembly and pacing became mandatory in edge proxies.
- **Security & Stability Fixes (`0.29.2` -> `0.30.2`)**: Patched C FFI use-after-free bugs (`0.29.2`), bounded `PathEvent` queues and defaulted HTTP/3 `SETTINGS_MAX_FIELD_SECTION_SIZE` to 32 KiB against header/path DoS (`0.29.3`), resolved upstream undefined-behavior and atomic-link race fixes in stream priority queues (`0.30.0`), and fixed connection-migration stalls (`0.30.2`) ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).

### `quinn-rs` `0.11.x` Strengths & Ecosystem Position

- **Async Ergonomics & Modularity**: `quinn` exposes native Rust futures on Tokio while keeping `quinn-proto` completely I/O-free for deterministic simulation testing (DST) and custom transports (such as `iroh` NAT hole-punching and `Corrosion` gossip).
- **Kernel UDP Offloads**: `quinn-udp` automatically leverages Linux UDP Generic Segmentation Offload (GSO) and Generic Receive Offload (GRO) to amortize syscalls across batched datagrams ([Accelerating QUIC Encryption in Wasm — arXiv:2611.01989](https://arxiv.org/pdf/2611.01989)).

## Benchmarks, Performance & Cross-Platform / Wasm / Android Realities

A November 2026 receiver-side study evaluating `quinn-proto 0.11.16` + `rustls 0.23.42` on Ubuntu 24.04.3 (Intel X540-AT2 10GbE) and Wasmtime 49.0.2 highlights the exact performance cliffs relevant to both stacks ([arXiv:2611.01989](https://arxiv.org/pdf/2611.01989)):

1. **Native 10GbE Bottleneck**: On x86_64 with AES-NI, cryptography is *secondary*—receiver-side per-packet processing dominates, and UDP GSO/GRO plus enlarged OS UDP receive buffers are critical. Undersized default socket buffers trigger silent drops that cause QUIC congestion control to back off long before CPU saturation.
2. **Pure-Wasm Cipher Gap**: Inside Wasmtime (where hardware AES-NI and GSO/GRO are unavailable), **ChaCha20-Poly1305 delivers 2.44x the goodput of AES-128-GCM without SIMD and 1.99x with WASM-SIMD**. Because `quinn-proto` supports pure-Rust `rustls-rustcrypto`, it can run inside Wasm runtimes where `quiche`'s BoringSSL C/C++ dependency cannot compile without heavy Emscripten/WASI shims.
3. **Android & Nix Cross-Compilation**: Building `quiche` in reproducible Nix flakes or Android NDK pipelines requires pinning BoringSSL's CMake/C++ toolchain and auditing C FFI memory safety. `quinn-rs` + `rustls` avoids C++ build-graph friction and ships cleanly across Linux, macOS, Windows, iOS, and Android.

## Failure Modes & Operational Risks

- **`quiche` Integration Complexity**: Because `quiche` is bring-your-own-event-loop, misimplementing timer wakeups, UDP ECN/GSO socket flags, or multi-packet PQ `ClientHello` pacing causes subtle stalls (unless adopting `tokio-quiche`). Its `0.x` semver cadence also brings breaking API shifts between minor releases ([quiche vs Quinn Comparison 2026](https://faun.dev/toolbox/quiche-vs-quinn/)).
- **`quinn-rs` HTTP/3 Maturity Gap**: Because Quinn deliberately excludes HTTP/3, workloads needing hardened public-internet HTTP/3 + QPACK termination rely on `hyperium/h3`, which has historically lagged `quiche::h3` on edge DoS hardening (e.g., QPACK header accordions and frame-parsing edge cases).
- **Post-Quantum Middlebox Fragmentation**: Enabling BoringSSL 5 ML-KEM defaults in `quiche` increases Initial flight size; networks with broken IP fragmentation or strict UDP-packet-size filters can drop multi-packet Initial handshakes unless clients fall back gracefully.

## Evidence Boundaries: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `quiche` is BSD-2-Clause, sans-I/O with a C API and integrated HTTP/3; `quinn` is MIT/Apache-2.0, Tokio-async with `quinn-proto` and `quinn-udp`, delegating HTTP/3 to `h3` ([quiche vs Quinn Comparison 2026](https://faun.dev/toolbox/quiche-vs-quinn/)).
  - `quiche` `0.30.0`–`0.30.2` shipped in December 2026 with upstream priority-queue UB/atomic-link fixes and connection-migration fixes ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).
  - In `arXiv:2611.01989` (`quinn-proto 0.11.16`, Wasmtime 49.0.2, 10GbE), ChaCha20-Poly1305 achieved 2.44x (no SIMD) and 1.99x (WASM-SIMD) the goodput of AES-128-GCM in Wasm, while native throughput depended heavily on GSO/GRO and UDP receive buffer sizing ([arXiv:2611.01989](https://arxiv.org/pdf/2611.01989)).
- **Vendor / Third-Party Rubric Claims**:
  - Third-party 2026 scoring rubrics rate `quiche` (78/100) and `quinn` (77/100) nearly tied overall, giving `quiche` an edge in congestion-control tuning (84 vs. 78) and `quinn` a decisive lead in ease of use and portability ([quiche vs Quinn Comparison 2026](https://faun.dev/toolbox/quiche-vs-quinn/)).
- **Speculation & Open Benchmarks**:
  - Direct head-to-head RPS and p99 tail-latency benchmarks of `tokio-quiche` (`0.23` + `quiche 0.30.2`) vs. `quinn 0.11` + `h3` under adversarial QPACK/MASQUE loads on `Fleet` hardware remain to be run internally.

## Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (P2P Identity, Sync & Mobile/Nix Portability)**: **Default to `quinn-rs` (`quinn-proto` + `quinn-udp`)**. It matches `iroh`, compiles cleanly in Nix and Android/iOS/Wasm builds without BoringSSL C++ toolchains, and keeps deterministic simulation testing straightforward.
- **`Fleet` & `Super` (Public-Internet Edge Proxies & MASQUE Gateways)**: **Use `quiche` (`0.30.2` via `tokio-quiche` / `pingora`)** at public-facing HTTP/3 ingress and MASQUE relays where battle-tested QPACK/HTTP/3 DoS hardening, BoringSSL FIPS/PQ parity with Cloudflare Edge, and BBR/HyStart++ tuning justify the C++ build cost.
- **`Launchpad` & `Roc`**: Keep `quinn-rs` (or `wtransport` over `quinn`) for Rust-to-browser WebTransport game/dev sessions where `iroh`/Tokio ergonomics matter; reserve `quiche` only if embedding a shared C FFI QUIC transport into a non-Rust `Roc` native host engine.

## Primary Citations

1. [`cloudflare/quiche` GitHub Releases (`0.28`–`0.30.2`)](https://github.com/cloudflare/quiche/releases)
2. [`quiche` `0.30.1` API & Source Reference — Docs.rs](https://docs.rs/crate/quiche/latest/source/src/lib.rs)
3. [`quiche` vs `Quinn`: QUIC Implementations Comparison (2026)](https://faun.dev/toolbox/quiche-vs-quinn/)
4. [Accelerating QUIC Encryption in WebAssembly Using WASM-SIMD (`quinn-proto 0.11.16`, `arXiv:2611.01989`, Nov 2026)](https://arxiv.org/pdf/2611.01989)
