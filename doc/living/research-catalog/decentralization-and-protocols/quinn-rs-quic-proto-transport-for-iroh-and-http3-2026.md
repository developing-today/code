# Quinn (`quinn 0.11.12` & `quinn-proto 0.11.19`, 2025–2026): Sans-I/O Rust QUIC Architecture, ECN/GSO UDP Layer, and 2026 Remote DoS CVE Hardening

- **Status**: `r2` (Deep Research)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [QUIC GSO/GRO, ECN & Multipath Tuning in Rust (`quinn-udp` / `iroh`) (Starter)](./quic-gso-gro-ecn-and-multipath-tuning-in-rust-starter.md)
  - [HTTP/3, WebTransport, MASQUE & Multipath QUIC (2026)](../protocols-standards/http3-webtransport-masque-multipath-quic-2026.md)

## 1. Executive Summary & Scope

**Quinn** (`quinn-rs/quinn`, Apache-2.0 / MIT) is the de facto pure-Rust implementation of IETF QUIC (RFC 9000/9001/9002), underpinning major Rust networking stacks including **Iroh** (via its QUIC integration/fork), **`h3`** (HTTP/3), **`wtransport`** (WebTransport), and **`rust-libp2p`**. As of late 2026 (**`quinn 0.11.12`**, Sep 14, 2026; **`quinn-proto 0.11.19`**, Sep 30, 2026), Quinn's clean three-crate sans-I/O architecture (`quinn-proto`, `quinn-udp`, `quinn`) remains the standard foundation for Rust QUIC—while two **2026 remote unauthenticated DoS CVEs (`CVE-2026-31812` and `CVE-2026-145176`)** underscore the necessity of pinning `quinn-proto >= 0.11.19` across all internet-facing services.

## 2. Architecture & Design Mechanics

- **Three-Crate Sans-I/O Separation**:
  1. **`quinn-proto`** (`0.11.19`): Pure deterministic QUIC state machine performing **zero I/O** internally. Accepts incoming packet buffers and timestamps, emits outgoing datagrams and timers—allowing custom event loops, C/C++ FFI, deterministic simulated-I/O unit tests, and Wasm builds (`web-time`, `wasm-bindgen-test`).
  2. **`quinn-udp`**: Low-level platform UDP socket wrapper exposing **ECN (Explicit Congestion Notification)**, **UDP GSO (Generic Segmentation Offload)**, and **GRO (Generic Receive Offload)** batching on Linux/Windows/macOS to avoid per-packet syscall bottlenecks.
  3. **`quinn`** (`0.11.12`): High-level async API built on Tokio (`async-std`/smol runtime traits also supported), exposing multiplexed bidirectional/unidirectional streams, unreliable application datagrams (RFC 9221), and ordered/unordered stream reads.
- **Pluggable Cryptography & Observability**: Defaults to `rustls ^0.23.5` with pluggable crypto providers (`aws-lc-rs ^1.9` or `ring ^1.17`) and `rustls-platform-verifier ^0.7` for OS trust stores, plus optional `qlog ^0.15.2` structured QUIC trace logging for diagnosing congestion/loss.

## 3. History & 2025–2026 Evolution

- **2018–2024**: Founded by Dirkjan Ochtman and Benjamin Saunders; reached `0.11.0` (May 2024) with `rustls 0.23`, `aws-lc-rs` support, and refined congestion control.
- **2025–2026 (`quinn-proto 0.11.10`–`0.11.19`, `quinn 0.11.7`–`0.11.12`)**:
  - Steady point releases across 2025 (`0.11.10`–`0.11.13`) and 2026 (`0.11.14` Mar 9 -> `0.11.15` Jun 22 -> `0.11.16` Jul 4 -> `0.11.17` Aug 17 -> `0.11.18` Sep 14 -> `0.11.19` Sep 30, 2026).
  - **Critical 2026 Security Patches**:
    - **`CVE-2026-31812`** (fixed in `quinn-proto 0.11.14`, Mar 9, 2026): Remote, unauthenticated **single-UDP-packet DoS panic** caused by calling `.unwrap()` when decoding attacker-controlled truncated varints in QUIC Initial packet transport parameters (`Err(UnexpectedEnd)`).
    - **`CVE-2026-145176`** (fixed in `quinn-proto 0.11.18`, Sep 14, 2026): Remote DoS panic (`CWE-617`) triggered when a peer advertises an oversized `min_ack_delay` transport parameter while `ACK_FREQUENCY` is enabled on a low-RTT link, causing `AckFrequencyState::candidate_max_ack_delay` to call `Duration::clamp` with inverted min/max bounds.
  - **Multipath QUIC Divergence**: Upstream Quinn continues tracking IETF Multipath QUIC (`issue #224`), while downstream P2P stacks like **Iroh** maintain specialized QUIC extensions/forks for hole-punching and multi-path relay-to-direct migration.

## 4. Design Trade-Offs & Failure Modes

| Dimension                          | Strength                                                                  | Trade-Off / Failure Mode                                                                                                                                                     |
| :--------------------------------- | :------------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Sans-I/O `quinn-proto`**         | Deterministic simulated-I/O testing; clean embedding into custom runtimes | Protocol-level parser bugs (like `CVE-2026-31812` `.unwrap()` or `CVE-2026-145176` `clamp` panic) crash the entire host process if panics abort or hit an unisolated reactor |
| **UDP GSO/GRO & ECN**              | High throughput on modern Linux kernels with low syscall overhead         | Firewalls/middleboxes or older container/Android kernels can drop ECN-marked or GSO-batched UDP packets, requiring runtime fallback detection                                |
| **Pure Rust + `aws-lc-rs`/`ring`** | Memory safety, zero OpenSSL C dependency                                  | `aws-lc-rs` adds C/CMake/NASM build complexity in cross-compilation/Nix compared to `ring` or pure-Rust crypto; `rustls` strictness rejects non-compliant certs              |
| **Multipath & NAT Traversal**      | Clean RFC 9000 connection migration                                       | Native multipath QUIC (`#224`) and P2P hole-punching are not turnkey in stock `quinn`; P2P apps generally layer `iroh` or `libp2p-quic` atop it                              |

## 5. Benchmarks, Standards & Verification Separation

- **Verified Facts (Primary Sources)**:
  - `quinn-proto 0.11.19` (Sep 30, 2026) and `quinn 0.11.12` (Sep 14, 2026) version history, dependency graph (`rustls ^0.23.5`, `aws-lc-rs ^1.9`, `ring ^1.17`, `qlog ^0.15.2`, `web-time ^1`), and three-crate architecture are directly verified on [Docs.rs `quinn-proto`](https://docs.rs/crate/quinn-proto/latest) and [Docs.rs `quinn`](https://docs.rs/crate/quinn/latest).
  - `CVE-2026-31812` (fixed in `0.11.14`, Mar 2026 — truncated varint `unwrap()` in Initial packet) and `CVE-2026-145176` (fixed in `0.11.18`, Sep 2026 — `min_ack_delay` `Duration::clamp` panic) are directly verified via vulnerability databases ([SentinelOne CVE-2026-31812](https://www.sentinelone.com/vulnerability-database/cve/CVE-2026-31812/), [Miggo CVE-2026-145176](https://www.miggo.io/vulnerability-database/cve/CVE-2026-145176)).
- **Speculation / Open Questions**:
  - Exact release timeline for `quinn 0.12` and stabilization of upstream IETF Multipath QUIC (`#224`) in mainline `quinn-proto`.

## 6. Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows / Android**: First-class native support via `quinn-udp` + Tokio; on Android, `rustls-platform-verifier` simplifies TLS trust verification, though UDP GSO/ECN behavior varies across carrier NATs and requires graceful fallback.
- **Browser Wasm**: Browsers do **not** expose raw UDP sockets, so `quinn` cannot open direct QUIC connections from browser Wasm (even though `quinn-proto` compiles to Wasm for testing/custom transports). Browser clients connect to `quinn` servers via **WebTransport** (`wtransport`/`h3`) or WebSockets.

## 7. Relevance to `developing-today/code` (`id`, `Fleet`, `Super`, Crate Audit)

- **Immediate Security Pin (`Cargo.lock` Audit)**: Verify that every crate in `developing-today/code` (including transitive `iroh`, `h3`, `wtransport`, or `libp2p` dependencies) resolves **`quinn-proto >= 0.11.19`** and **`quinn >= 0.11.12`** (or carries backported patches for **`CVE-2026-31812`** and **`CVE-2026-145176`**).
- **Sans-I/O + Clippy Panic Discipline**: `CVE-2026-31812` is a textbook reminder of why `developing-today/code`'s strict Clippy deny-list (`.unwrap()`, `.expect()`, `panic!()` banned in non-test library code) prevents single-packet remote DoS vulnerabilities in network parsers.

## 8. Primary Citations

1. [Docs.rs — `quinn-proto 0.11.19` (Sep 30, 2026)](https://docs.rs/crate/quinn-proto/latest)
2. [Docs.rs — `quinn 0.11.12` (Sep 14, 2026)](https://docs.rs/crate/quinn/latest)
3. [CVE-2026-31812: Quinn QUIC Protocol DoS via Truncated Varint (Mar 2026)](https://www.sentinelone.com/vulnerability-database/cve/CVE-2026-31812/)
4. [CVE-2026-145176: `quinn-proto` DoS via `min_ack_delay` Transport Parameter (Dec 2026)](https://www.miggo.io/vulnerability-database/cve/CVE-2026-145176)
