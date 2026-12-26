# `dimpl` (`algesten/dimpl`, 2026): Pure-Rust `forbid(unsafe_code)` Sans-I/O DTLS 1.2/1.3 with `X25519MLKEM768` Post-Quantum Key Exchange, PSK Mode, and DTLS-SRTP for `str0m`, `webrtcbin2`/FCast, `id`, and ROC Arcade

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch**: `research-library-lane2-b089-v1`
- **Date**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [`algesten/dimpl` GitHub Repository](https://github.com/algesten/dimpl) (MIT OR Apache-2.0, MSRV Rust `1.89.0`, 446 commits)
  - [FCast `webrtcbin2` OpenSSL-to-`dimpl` Port (`gitlab.futo.org/fcast/webrtcbin2`)](https://gitlab.futo.org/fcast/webrtcbin2?rev=827eed7e10188e59e19ce894ab9fe2199cea0a66) (2026-09-16)
  - [Rosenpass Tool Documentation (`rosenpass.eu/docs/rosenpass-tool/`)](https://rosenpass.eu/docs/rosenpass-tool/) (adjacent PQ UDP key-exchange comparison)

## 1. Executive Summary

`dimpl` ([`algesten/dimpl`](https://github.com/algesten/dimpl)) is a pure-Rust, synchronous, **Sans-I/O DTLS 1.2 and DTLS 1.3** state machine built originally for WebRTC (powering `str0m`) and now adopted independently by GStreamer/Rust media pipelines such as [FCast `webrtcbin2`](https://gitlab.futo.org/fcast/webrtcbin2?rev=827eed7e10188e59e19ce894ab9fe2199cea0a66). Across its entire codebase, `dimpl` enforces `#![forbid(unsafe_code)]`, avoids C toolchains (`OpenSSL`, `aws-lc`, `cmake`) when paired with its RustCrypto provider, and gives callers deterministic control over buffers, timers, and UDP socket I/O.

For `developing-today/code`, `dimpl` fills a specific transport-security gap alongside QUIC/Iroh (`quinn`/`noq`) and Noise (`snow`):

1. **Zero-C, Zero-`unsafe` WebRTC & UDP Datagram Security**: Eliminates OpenSSL/BoringSSL/CMake build friction for Android/cross-compile targets, `id` peer-to-peer media/data channels, and ROC Arcade browser-to-native WebRTC sessions (complementing the pending Lane 2 `b088` `str0m` vs. `webrtc-rs` analysis).
2. **Post-Quantum `X25519MLKEM768` in DTLS 1.3**: Supports hybrid post-quantum key exchange with explicit `ClientHello` fragmentation and `HelloRetryRequest` (HRR) negotiation rules—aligning DTLS transport security with the `X25519MLKEM768` posture already tracked for Iroh (`v0.95`–`v0.97` / `noq`) and Nebula.
3. **Certificate-Free DTLS 1.2 PSK (`Dtls::new_12_psk`)**: Enables lightweight pre-shared-key datagram sessions (`PSK_AES128_CCM_8` and `ECDHE_PSK_CHACHA20_POLY1305_SHA256`) via a `PskResolver` trait without X.509 certificate overhead, useful for LAN/homelab or constrained-peer UDP links.
4. **Full DTLS-SRTP Profile Coverage**: Exports keying material for all three RFC 5764 / RFC 7714 profiles (`SRTP_AEAD_AES_256_GCM`, `SRTP_AEAD_AES_128_GCM`, `SRTP_AES128_CM_SHA1_80`) while enforcing Extended Master Secret (RFC 7627) in DTLS 1.2.

## 2. Architecture, Scope & Explicit Non-Goals

| Dimension                    | `dimpl` Design Choice                                                                                             | Engineering Consequence                                                                                                                                                                   |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Execution Model**          | Synchronous **Sans-I/O** state machine                                                                            | Event-loop agnostic (`tokio`, `smol`, raw `UdpSocket`, embedded game tick loops, or deterministic unit tests with simulated clocks).                                                      |
| **Memory Safety**            | `#![forbid(unsafe_code)]` crate-wide                                                                              | Zero unsafe FFI or pointer casts inside the DTLS state machine; auditable pure-Rust record/handshake parsing.                                                                             |
| **MSRV & Licensing**         | Rust `1.89.0`; dual-licensed `MIT OR Apache-2.0`                                                                  | Permissive licensing compatible with `developing-today/code`; requires modern Rust toolchain (`>= 1.89.0`).                                                                               |
| **Certificate Verification** | Signature verification only; **zero PKI validation**                                                              | Emits `Output::PeerCert(&[u8])` (leaf DER bytes). Caller must enforce WebRTC SDP fingerprint matching, key pinning, or custom chain validation.                                           |
| **Error Semantics**          | **Fatal-only `Err`**; silent drop for transport noise                                                             | Malformed datagrams and replayed/out-of-window records are logged at `debug!` and dropped internally; any `Err` requires dropping the `Dtls` instance and starting fresh.                 |
| **Explicit Non-Goals**       | No DTLS 1.0, no async, no `no_std` (requires allocation), no RSA, no DHE, no session resumption, no renegotiation | Dramatically shrinks attack surface and state-machine complexity; aligns with WebRTC (which performs a full handshake on ICE restart) but rules out legacy non-EMS / RSA-only DTLS peers. |

## 3. Version Selection & Cryptographic Surface

### 3.1 Four Constructors

`dimpl` exposes four explicit entry points so applications can either pin a protocol version/auth mode or negotiate dynamically:

- **`Dtls::new_12`**: Explicit DTLS 1.2 certificate-based handshake (ECDSA leaf certificate).
- **`Dtls::new_12_psk`**: Explicit DTLS 1.2 pre-shared-key handshake without certificates, backed by the caller's `PskResolver` trait implementation.
- **`Dtls::new_13`**: Explicit DTLS 1.3 handshake (enables immediate preferred key-share transmission, including hybrid PQ).
- **`Dtls::new_auto`**: Auto-senses DTLS 1.2 vs. DTLS 1.3 by inspecting the `supported_versions` extension on the first incoming `ClientHello`.

### 3.2 Cipher Suites, Key Exchange & SRTP Profiles

| Protocol / Mode     | Supported Suites / Profiles                                                                              | Notes                                                                                                   |
| ------------------- | -------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| **DTLS 1.2 (Cert)** | `ECDHE_ECDSA_AES256_GCM_SHA384`, `ECDHE_ECDSA_AES128_GCM_SHA256`, `ECDHE_ECDSA_CHACHA20_POLY1305_SHA256` | AEAD only (zero CBC/EtM); Extended Master Secret (RFC 7627) negotiated and **enforced**.                |
| **DTLS 1.2 (PSK)**  | `PSK_AES128_CCM_8`, `ECDHE_PSK_CHACHA20_POLY1305_SHA256`                                                 | No X.509 certificates required; resolved via `PskResolver`.                                             |
| **DTLS 1.3**        | `TLS_AES_128_GCM_SHA256`, `TLS_AES_256_GCM_SHA384`, `TLS_CHACHA20_POLY1305_SHA256`                       | AEAD only; supports classical and hybrid PQ key exchange.                                               |
| **Key Exchange**    | ECDHE (`P-256`, `P-384`), `X25519`, hybrid PQ **`X25519MLKEM768`** (DTLS 1.3)                            | Certificate signatures remain classical ECDSA (`P-256/SHA-256`, `P-384/SHA-384`).                       |
| **DTLS-SRTP**       | `SRTP_AEAD_AES_256_GCM`, `SRTP_AEAD_AES_128_GCM`, `SRTP_AES128_CM_SHA1_80`                               | RFC 5764 & RFC 7714 keying material exported via `Output::KeyingMaterial(KeyingMaterial, SrtpProfile)`. |

### 3.3 Post-Quantum `X25519MLKEM768` Negotiation & Fragmentation Rules

Both built-in crypto providers in `dimpl` support `X25519MLKEM768` for DTLS 1.3, with distinct client/server behaviors designed to keep UDP handshakes reliable across MTU limits while preserving DTLS 1.2 fallback when needed:

1. **Explicit DTLS 1.3 Clients (`Dtls::new_13`)**: Transmit their preferred key share immediately in the initial `ClientHello`, automatically fragmenting the `ClientHello` across DTLS handshake fragments as required by the larger ML-KEM-768 key share.
2. **Auto-Sense Clients (`Dtls::new_auto`)**: Send a smaller classical key share initially and advertise `X25519MLKEM768` in supported groups, allowing a DTLS 1.3 server to request the hybrid share via `HelloRetryRequest` (HRR) while remaining compatible with DTLS 1.2 peers.
3. **Server Preference Order**: Servers prefer mutually supported post-quantum groups in server preference order—consuming the PQ share immediately if present or issuing an HRR even when a usable classical share was already sent. Only if no mutually supported PQ group exists does the server fall back to the first usable classical share in client preference order.
4. **Policy Override**: Callers customize or disable hybrid PQ via `ConfigBuilder::kx_groups`; omitting `X25519MLKEM768` disables PQ key exchange cleanly.

## 4. Sans-I/O 3-Call Drive Loop & Error Contract

Every integration drives `dimpl` through three synchronous methods:

1. **`Dtls::handle_packet(&mut self, packet: &[u8])`**: Feeds a single complete UDP datagram into the state machine.
2. **`Dtls::poll_output<'a>(&mut self, buf: &'a mut [u8]) -> Output<'a>`**: Drains all pending outbound work and state events in a loop until `Output::Timeout(Instant)` is returned:
   - `Output::Packet(&[u8])` — encrypted/handshake datagram to transmit on the UDP socket.
   - `Output::BufferTooSmall { needed }` — caller must resize `out_buf` to at least `needed` bytes and re-poll (prevents silent truncation or hidden heap growth).
   - `Output::Timeout(Instant)` — next retransmission/handshake deadline; caller arms its timer and yields.
   - `Output::Connected` — handshake completed; application data can flow.
   - `Output::PeerCert(&[u8])` — peer's leaf DER certificate for mandatory caller-side fingerprint/pin verification.
   - `Output::KeyingMaterial(KeyingMaterial, SrtpProfile)` — exported SRTP master keys and negotiated profile.
   - `Output::ApplicationData(&[u8])` — decrypted peer payload.
   - `Output::CloseNotify` — clean peer shutdown signal.
3. **`Dtls::handle_timeout(&mut self, now: Instant)`**: Advances retransmission and handshake timers when the deadline from `Output::Timeout(Instant)` expires.

**Critical Integration Rule (Fatal-Only Errors)**: Unlike socket-level TLS wrappers where callers must distinguish `WouldBlock` or transient framing errors from fatal alerts, `dimpl` absorbs unreliable-UDP noise internally (`debug!` drop). Therefore, **any `Err` from `handle_packet`, `handle_timeout`, `send_application_data`, or `close` is terminal**: the caller must drop the `Dtls` instance and establish a fresh session rather than attempting to keep polling.

## 5. Real-World Non-`str0m` Validation: FCast `webrtcbin2` Port (Sep 2026)

In September 2026, [FCast's `webrtcbin2`](https://gitlab.futo.org/fcast/webrtcbin2?rev=827eed7e10188e59e19ce894ab9fe2199cea0a66) ported GStreamer's `gst-plugins-rs` `webrtcbin2` DTLS layer from OpenSSL to `dimpl`, providing concrete production evidence outside `str0m`:

- **Build-Chain Elimination**: Switched to `dimpl` with RustCrypto only—removing `OpenSSL`, `aws-lc`, `cmake`, and all C compiler dependencies from the DTLS layer.
- **SRTP Profile Fix**: Upstream OpenSSL wiring only handled `SRTP_AES128_CM_SHA1_80` and hit `unreachable!()` on GCM profiles; switching to `dimpl` enabled all three RFC 5764 / RFC 7714 profiles (`SRTP_AEAD_AES_256_GCM`, `SRTP_AEAD_AES_128_GCM`, `SRTP_AES128_CM_SHA1_80`).
- **Timer Precision**: Replaced fixed 500 ms re-polling loops with `dimpl`'s native `Output::Timeout(Instant)` retransmission schedule.
- **Legacy Interoperability Caveat**: Because `dimpl` strictly enforces Extended Master Secret (RFC 7627) in DTLS 1.2, very old embedded DTLS peers that omit EMS cannot complete a handshake with `dimpl`.

## 6. Comparative Protocol Positioning in `developing-today/code`

| Protocol / Crate                 | Transport Role                                 | Post-Quantum Status (2026)                         | Unsafe / C Toolchain                                               | Best Fit in `developing-today/code`                                                                                 |
| -------------------------------- | ---------------------------------------------- | -------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| **`dimpl`** (`algesten/dimpl`)   | Sans-I/O DTLS 1.2 / 1.3 + DTLS-SRTP + PSK      | `X25519MLKEM768` in DTLS 1.3 (HRR + fragmentation) | `#![forbid(unsafe_code)]`; pure RustCrypto option (zero C/`cmake`) | WebRTC (`str0m` / `webrtcbin2`) for `id` & ROC Arcade browser bridges; lightweight UDP PSK sessions (`new_12_psk`). |
| **Iroh / `noq` / `quinn-proto`** | QUIC streams + datagrams + NAT traversal       | `X25519MLKEM768` (Iroh `v0.95`–`v0.97`)            | Rustls / `aws-lc-rs` or RustCrypto                                 | Primary native-to-native P2P transport for `id`, `fleet`, and `super`.                                              |
| **Noise (`snow` / PQNoise)**     | Lightweight 1-RTT / 0-RTT encrypted channels   | PQNoise / ML-KEM variants                          | Pure Rust (`snow`)                                                 | Custom non-WebRTC binary protocols where X.509/DTLS framing is unnecessary.                                         |
| **WebTransport (`wtransport`)**  | Browser-to-Rust HTTP/3 streams & datagrams     | Inherits QUIC/TLS 1.3 provider                     | Rust + `quinn`                                                     | Browser clients that support WebTransport directly without WebRTC ICE/SDP/SRTP.                                     |
| **Rosenpass** (`rosenpass-tool`) | Out-of-band PQ key exchange for WireGuard PSKs | Classic McEliece + Kyber (2-minute PSK rotation)   | Rust wrapping C `libsodium` + `liboqs`                             | Homelab/mesh WireGuard overlay PQ hardening (queued for dedicated Lane 2 follow-up).                                |

## 7. Actionable Architecture Ideas for `developing-today/code`

1. **ROC Arcade & `id` Browser-Bridge DTLS Layer**: When pairing `str0m` (pending Lane 2 `b088`) with `id` or ROC Arcade WebRTC gateways, standardize on `dimpl` with the pure-RustCrypto backend so Linux, macOS, and Android builds stay free of `OpenSSL`/`cmake` cross-compilation breaks while gaining `SRTP_AEAD_AES_256_GCM` and `X25519MLKEM768` DTLS 1.3 readiness.
2. **Deterministic Sans-I/O Simulation Harness**: Because `dimpl` drives off explicit `Instant` clocks and byte slices (`handle_packet` / `poll_output` / `handle_timeout`), wrap a tiny in-memory packet-loss/reorder/MTU-fragmentation test harness to verify `X25519MLKEM768` fragmented `ClientHello` handshakes and `Output::PeerCert` SDP fingerprint enforcement without live sockets.
3. **Certificate-Free LAN/Cluster UDP Control Links (`Dtls::new_12_psk`)**: Evaluate `Dtls::new_12_psk` (`ECDHE_PSK_CHACHA20_POLY1305_SHA256`) for short-lived, pre-provisioned UDP control or telemetry channels where a full QUIC connection or X.509 PKI is heavier than needed, noting that PSK mode is currently DTLS 1.2 (classical ECDHE) rather than DTLS 1.3 PQ.
4. **Caller-Side Fingerprint Pinning Guardrail**: Any wrapper around `dimpl` in `developing-today/code` must treat `Output::PeerCert(&[u8])` as a mandatory verification gate (computing the SHA-256 fingerprint and rejecting the session before forwarding `ApplicationData` or installing `KeyingMaterial`), since `dimpl` intentionally skips PKI validation.

## 8. Related Research Catalog Entries

- [Iroh 0.95 to 0.97: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Noise Protocol (`snow` Rust) and PQNoise ML-KEM (2026)](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
- [`quinn-rs` / `quinn-proto`: QUIC Transport for Iroh and HTTP/3 (2026)](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- [`wtransport` 0.6 to 0.7.2 (2025–2026): Rust WebTransport over HTTP/3 (`quinn`), `accept_with_headers`, and Browser-to-Rust Streams (2026)](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [Slack Nebula 1.9.7 to 1.12.0: TUN/UDP Offloads, FIPS 140-3, and Dec 2026 PQ ML-KEM (2026)](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)
