# Rust Sans-I/O WebRTC in Late 2026: `webrtc-rs` (`v0.20`–`v0.21.4`, `rtc`, `rtc-crypto`, `sfu`) vs. `str0m` (`dimpl` DTLS, `&mut self`) for `id`, `ROC Arcade`, and `Fleet`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Living research note (strictly additive)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`webrtc` crate (`v0.21.4`, Dec 14, 2026) on lib.rs](https://lib.rs/crates/webrtc)
  - [`webrtc-rs` v0.20.0 Sans-I/O rewrite announcement (Jul 31, 2026)](https://webrtc.rs/blog/2026/07/31/announcing-webrtc-v0.20.0.html)
  - [`sfu` v0.20.0-rc.3 Sans-I/O SFU announcement (Jul 13, 2026)](https://webrtc.rs/blog/2026/07/13/announcing-sfu-v0.20.0-rc.3.html)
  - [`webrtc-rs/rtc` repository](https://github.com/webrtc-rs/rtc) and [`webrtc-rs/webrtc` releases](https://github.com/webrtc-rs/webrtc/releases)
  - [`algesten/str0m` repository (live Dec 2026 state)](https://github.com/algesten/str0m)

## 1. Executive Framing: Why Pure-Rust Sans-I/O WebRTC Matters Now

For browser-reachable real-time media and unreliable/ordered DataChannels across `id`, `ROC Arcade`, and `Fleet`, WebRTC remains the universal fallback and peer-traversal baseline even as WebTransport/HTTP/3 and MoQT mature. Until 2026, Rust developers faced a sharp architectural split: **`str0m`** offered a zero-thread, zero-async, pure Sans-I/O state machine designed primarily for SFUs, while **`webrtc-rs`** carried a heavy Tokio-coupled async runtime with per-callback `Arc<Mutex<_>>` closures.

Between March and December 2026, that divide narrowed dramatically in architecture while sharpening in operational trade-offs:

1. **`webrtc-rs` completed its Sans-I/O rewrite (`v0.20.0` → `v0.21.4`)**: The stack split cleanly into **`rtc`** (pure-Rust Sans-I/O ICE/STUN/TURN/mDNS/DTLS/SCTP/SRTP core with ~95%+ W3C API coverage), **`webrtc`** (thin runtime-agnostic async wrapper with a single `PeerConnectionEventHandler` trait and Quinn-style `Runtime` abstraction), **`rtc-crypto`** (pluggable `RTCCryptoProvider` + `RTCRandom`), and lockstep **`sfu`**. `v0.21.4` (Dec 14, 2026) represents the pre-1.0 API freeze hardening pass.
2. **`str0m` doubled down on `&mut self` purity and `dimpl 0.9.0`**: Created by Martin Algesten (Lookback), `str0m` retains zero internal threads, zero async tasks, zero internal `Instant::now()` calls, and zero `Rc`/`Mutex`/`mpsc`/`Arc` (save one `Arc` on Windows+OpenSSL), while bumping its pure-Rust DTLS engine **`dimpl`** to **`0.9.0`**, raising MSRV to **Rust 1.89**, refusing OpenSSL DTLS 1.2 CBC suites, and enforcing RFC 6544 §6.2 TCP ICE `tcptype` filtering.

Choosing between them is no longer "Sans-I/O vs. Tokio-coupled"; it is **pure `&mut self` state-machine ownership (`str0m`) vs. batteries-included W3C + pluggable async runtime (`webrtc-rs` `v0.21.4`)**.

## 2. Side-by-Side Architecture Comparison (Late 2026)

| Dimension                     | `webrtc-rs` (`webrtc` `v0.21.4` / `rtc` / `sfu`)                                                                                                                                              | `str0m` (`algesten/str0m`, Dec 2026)                                                                                                                          |
| :---------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **License & Edition / MSRV**  | Dual MIT / Apache-2.0; Rust 2024 edition                                                                                                                                                      | Dual MIT / Apache-2.0; MSRV Rust 1.89                                                                                                                         |
| **Adoption Signal**           | ~1.61M downloads/month (#1 in Video on lib.rs); 226 crates (124 direct); 76 releases                                                                                                          | 696 stars, 190 forks, 50 tags, 950 dependents, 101 contributors                                                                                               |
| **Core Model**                | Sans-I/O `rtc` core + thin async `webrtc` driver (`PeerConnectionDriver`) + lockstep `sfu`                                                                                                    | Pure Sans-I/O `&mut Rtc` state machine; zero threads, zero async tasks, zero internal clock                                                                   |
| **Async / Runtime Coupling**  | Additive features: `runtime-tokio` (default), `runtime-smol`, `runtime-mock` (`MockRuntime`); custom runtimes via `--no-default-features` + `with_runtime`; re-exports `quinn-udp` types      | Completely runtime-agnostic (caller owns sockets, threads/async loop, and `Instant` clock)                                                                    |
| **Concurrency & Locks**       | Object-safe `PeerConnection` trait + single `PeerConnectionEventHandler` trait (replaces legacy per-callback `Arc<Mutex<_>>`)                                                                 | Zero `Rc`/`Mutex`/`mpsc`/`Arc` (except 1 `Arc` on Windows+OpenSSL); safe `catch_unwind` isolation per session                                                 |
| **Crypto Backends**           | `rtc-crypto` (`RTCCryptoProvider` + `RTCRandom`); additive `crypto-ring` (default) & `crypto-aws-lc-rs`; per-connection override via `SettingEngine::set_crypto_provider` + conformance suite | Default `str0m-aws-lc-rs` (`dimpl 0.9.0` + AWS-LC-RS); `str0m-rust-crypto` (`dimpl` + RustCrypto), `str0m-openssl`, `str0m-apple-crypto`, `str0m-wincrypto`   |
| **Media & SDP Surface**       | ~95%+ W3C PeerConnection API; `MediaEngine` (removed default `video/ulpfec` PT 116 in `v0.21`)                                                                                                | Frame Mode (`Event::MediaData`, `Writer::write`) default, RTP Mode (`set_rtp_mode(true)`) for SFUs, plus SDP-free `DirectApi`                                 |
| **P2P / NAT Traversal Scope** | Full ICE + STUN + TURN + mDNS in `rtc` core                                                                                                                                                   | ICE + STUN; explicitly omits TURN client, NIC enumeration, adaptive jitter buffer, and media codecs                                                           |
| **Mobile CI Status**          | Pure Rust crates; cross-compiles cleanly with `ring` / `aws-lc-rs`                                                                                                                            | Linux/macOS/Windows (`x86_64` + `aarch64`) compiled & tested; **`aarch64-linux-android` and `aarch64-apple-ios` compiled (`✅`) but NOT tested (`❌`) in CI** |

## 3. Deep Dive: `webrtc-rs` `v0.20` → `v0.21.4` Pre-1.0 Freeze

### 3.1 Layered Split (`rtc`, `webrtc`, `rtc-crypto`, `sfu`)

The `v0.20.0` release (Jul 31, 2026) re-architected `webrtc-rs` around a strict Sans-I/O protocol core (`rtc`), with `webrtc` acting as a ~14K SLoC async facade (inside a ~1M SLoC full dependency tree). Rather than registering dozens of boxed closures wrapped in `Arc<Mutex<_>>`, callers implement a single `PeerConnectionEventHandler` trait driven by a background `PeerConnectionDriver`.

Critically for our `iroh` / QUIC stack, `webrtc`'s Quinn-style `Runtime` trait re-exports `quinn-udp` primitives (`Transmit`, `RecvMeta`, `EcnCodepoint`, `UdpSockRef`, `UdpSocketState`). Enabling `runtime-mock` unlocks `MockRuntime` with a virtual clock so tests can advance 30 seconds instantaneously and exercise real ICE, DTLS, and SCTP state transitions with zero real sockets or wall-clock sleeps.

### 3.2 `rtc-crypto` Neutrality & `v0.21` Performance Hardening

Across `v0.21.0` (Sep 19, 2026) through `v0.21.4` (Dec 14, 2026), the maintainers froze pre-1.0 ergonomics (`#[non_exhaustive]` on public enums, sealed crate-internal traits) and landed substantial hot-path crypto and SCTP fixes:

- **Additive Crypto Providers**: Both `crypto-ring` (default) and `crypto-aws-lc-rs` can be enabled simultaneously without feature-unification conflicts; per-connection overrides (`SettingEngine::set_crypto_provider`) allow FIPS modules or non-exportable HSM/KMS keys, validated against `rtc_crypto::conformance::assert_provider`.
- **Measured Crypto Speedups**:
  - SRTP MAC context keyed once per context (~40% faster per RTCP packet).
  - DTLS CBC record MACs keyed at epoch setup (~4–7% faster).
  - Batched AES-CTR (~9–10% faster on 1200-byte payloads).
  - Built-in CSPRNG eliminating per-record OS entropy reads, cutting DTLS GCM record encryption from **1.015 µs to 262 ns**.
- **SCTP & DataChannel Correctness**:
  - Reliable DataChannel back-pressure now halts core pulls when consumers lag so the SCTP receive window throttles the remote peer instead of silently dropping messages—without stalling concurrent RTP media.
  - Initial T1-init/T1-cookie RTO reduced from 3s (RFC 4960) to **1s (RFC 9260 §16)**.
  - Inbound `DATA_CHANNEL_OPEN` packets are held until the SCTP association reaches Established; SCTP stream-ID assignment is deferred until the DTLS role resolves (`#886`), and an SCTP zero-window deadlock (`#887`) was fixed.

## 4. Deep Dive: `str0m` + `dimpl 0.9.0` Operational Invariants

`str0m` trades away W3C API completeness and TURN/NIC helpers in exchange for an unusually disciplined Sans-I/O contract that shines inside deterministic engines and high-density SFUs:

1. **The Single-Mutation Invariant**: Every `&mut Rtc` mutation (`handle_input`, `Writer::write`, `Channel::write`, `SdpApi::apply`, `DirectApi::*`) **must** be followed by draining `poll_output()` until `Output::Timeout` before performing the next mutation. Violating this invariant breaks internal state assumptions.
2. **Mandatory `Rtc::accepts(&input)` Source Gating**: `Rtc::handle_input` intentionally does **not** verify source addresses on incoming DTLS, RTP, or RTCP packets. Callers multiplexing UDP sockets must gate packets through `Rtc::accepts(&input)` first so stray or spoofed DTLS datagrams cannot disrupt an active handshake.
3. **Fail-Fast + Lock-Free Panic Isolation**: `str0m` panics on internal invariant violations (never on untrusted network input, which is actively fuzzed past SRTP and ICE). Because `Rtc` holds no locks or background threads, a server or SFU can wrap a peer session in `std::panic::catch_unwind`, drop the faulted `Rtc`, and keep all other sessions alive with zero lock poisoning.
4. **Late-2026 Security & Parser Hardening**: Recent commits bumped `dimpl` to **`0.9.0`** (bringing pure-Rust DTLS 1.2/1.3 and hybrid PQ alignment—see our companion `dimpl` note), refused OpenSSL DTLS 1.2 CBC cipher suites, added RFC 6544 §6.2 TCP ICE `tcptype` filtering, and accelerated Annex B NAL scanning with `memchr`.
5. **Explicit Non-Goals**: `str0m` is heavily battle-tested as an **SFU** (less so in symmetric P2P topologies). If you need a TURN client, automatic NIC enumeration, an adaptive jitter buffer, or media encode/decode, you must supply them outside `str0m`.

## 5. Architectural Recommendations for `id`, `ROC Arcade`, and `Fleet`

- **`ROC Arcade` (deterministic game loop + browser multiplayer / spectating)**:
  - **Prefer `str0m` (`DirectApi` + DataChannels / RTP Mode)** when driving WebRTC directly from a deterministic game-engine tick or SFU relay. Because `str0m` accepts an injected `Instant` clock and has zero hidden threads/allocations across locks, it fits lockstep/rollback simulation loops and `catch_unwind` room isolation cleanly. Enforce `Rtc::accepts(&input)` on shared UDP sockets and pair with `dimpl 0.9.0` (`str0m-aws-lc-rs` or `str0m-rust-crypto`).
  - **Caveat for Android/iOS builds**: Since `str0m` compiles but does **not** run CI tests on `aarch64-linux-android` or `aarch64-apple-ios`, any mobile `ROC Arcade` host must add a dedicated on-device/emulator DTLS + ICE + DataChannel smoke test before shipping.
- **`id` (browser-to-node peer sync fallback & NAT traversal)**:
  - **Prefer `webrtc` `v0.21.4` (`rtc` core + `rtc-crypto`)** when P2P TURN fallback, mDNS local-candidate discovery, and reliable DataChannel back-pressure are mandatory. Its `quinn-udp` runtime re-exports align naturally with `iroh`'s QUIC transport layer, and `MockRuntime` gives `id` fast deterministic integration tests for ICE/DTLS/SCTP without flaky live sockets.
  - Use `SettingEngine::set_crypto_provider` if `id` later binds DTLS identities to hardware-backed keys (Android Keystore / Apple Secure Enclave / HSM).
- **`Fleet` (edge SFU / WHIP ingest / relay nodes)**:
  - Evaluate **`str0m` in RTP Mode** for lightweight, single-binary WHIP/WHEP or room SFUs where panic isolation and minimal dependency footprint matter most, versus **`webrtc-rs`'s `sfu` crate** when W3C parity or lockstep updates with `rtc` are prioritized. Keep MoQT/WebTransport as the long-term browser media path once Safari WebTransport/MoQT interop stabilizes.

## 6. Related Catalog Notes

- [Pure-Rust Sans-I/O DTLS 1.2/1.3 (`dimpl`) for `str0m`, `id`, and `ROC Arcade`](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md)
- [WebTransport over HTTP/3 (draft-17), Safari 26.4, and MoQT (draft-23) vs. WHIP (RFC 9725)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- [Cloudflare `moq-rs` (draft-18) vs. `moq.dev` `moq-lite` and WebTransport WGLC Wire Interop](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
- [`wtransport` 0.6 to 0.7.2: Rust WebTransport over HTTP/3 & Quinn](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [MASQUE `CONNECT-UDP-LISTEN`, Bound UDP Proxying, and ICE Traversal](./masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026.md)
- [Iroh 1.5 to 1.7: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
