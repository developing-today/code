# `iroh-h3` / `iroh-h3-axum` 0.5.0, `octoii-iroh-h3` (RFC 9220), and `iroh-roq` (RTP over QUIC): P2P HTTP/3 and Real-Time Media Protocols over Iroh for `Id`, `Fleet`, and `Launchpad` (2026)

- **Status**: Living research catalog note (Lane 2 — Decentralization & Protocols)
- **Last verified**: 2026-12-29
- **Refs**: `#20785`
- **Scope**: Application-layer protocol adapters running over **Iroh** peer-to-peer QUIC endpoints without DNS or CA-signed TLS certificates: **`iroh-h3` `0.4.0` / `iroh-h3-axum` `0.5.0` / `iroh-h3-client` `0.6.0`** (`Le-Maz/iroh-h3`), **`octoii-iroh-h3` `0.4.0`** (`RFC 9220` Extended CONNECT), and **`iroh-roq` `0.1.0` / `callme`** (`n0-computer/iroh-roq`, `draft-ietf-avtcore-rtp-over-quic-14`), evaluated against `hyperium/h3`, `moq-dev`, and `Id`/`Fleet`/`Launchpad` architecture.

## Executive Summary

Iroh's pluggable ALPN router lets applications multiplex bespoke protocols over NAT-traversed, Ed25519-authenticated QUIC connections (with post-quantum `X25519MLKEM768` enabled by default in Iroh's December 2026 releases) ([Iroh Protocols](https://www.iroh.computer/proto); [Iroh Releases](https://github.com/n0-computer/iroh/releases)). Two distinct adapter families bridge standard internet protocols onto Iroh endpoints:

1. **HTTP/3 over Iroh (`iroh-h3` `0.4.0`, `iroh-h3-axum` `0.5.0`, `iroh-h3-client` `0.6.0`, updated Dec 2026; MIT)**: Adapts `iroh::endpoint::Connection` to `hyperium/h3`'s `h3::quic::Connection` trait, allowing standard **Axum** web services and HTTP/3 clients to talk directly over Iroh P2P links with zero public DNS or ACME/CA certificates ([Le-Maz/iroh-h3](https://github.com/Le-Maz/iroh-h3); [Le-Maz crates.io](https://crates.io/users/Le-Maz)). In November 2026, **`octoii-iroh-h3` `0.4.0`** (MIT, 431 SLoC) extended the pattern for `Octoii Tunnel` with explicit **RFC 9220 Extended CONNECT** stream support ([octoii-iroh-h3 crates.io](https://crates.io/crates/octoii-iroh-h3)).
2. **Real-Time Media via RTP over QUIC (`iroh-roq` `0.1.0` + `callme`, MIT/Apache-2.0)**: Official `n0-computer` prototype (~500 SLoC, MSRV 1.81) mapping IETF **RTP over QUIC (RoQ)** (`draft-ietf-avtcore-rtp-over-quic-14`) onto an Iroh protocol, demonstrated by `callme` (Opus audio + `cpal` + echo cancellation on desktop and Android) ([n0-computer/iroh-roq](https://github.com/n0-computer/iroh-roq); [iroh-roq crates.io](https://crates.io/crates/iroh-roq); [n0-computer/callme](https://github.com/n0-computer/callme)). However, `iroh-roq` has remained at `0.1.0` since February 2025 (pre-Iroh 1.0), and `draft-ietf-avtcore-rtp-over-quic-14` expired in September 2025 after WGLC ([IETF Datatracker RoQ](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/)), making **MoQ (`moq-dev` / `web-transport-iroh`)** the stronger forward path for browser-compatible real-time media while **`iroh-h3-axum`** is immediately actionable for P2P Axum APIs.

## 1. Architecture & Protocol Comparison

| Adapter / Stack                                   | Latest Verified State (Dec 2026)               | License          | Wire / Standard Basis                                                       | Strengths                                                                                                                                              | Primary Risks & Gaps                                                                                                                                                                             |
| ------------------------------------------------- | ---------------------------------------------- | ---------------- | --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`iroh-h3` / `iroh-h3-axum` / `iroh-h3-client`** | `0.4.0` / `0.5.0` / `0.6.0` (updated Dec 2026) | MIT              | `hyperium/h3` (RFC 9114) over `iroh::endpoint::Connection`                  | Zero-DNS/zero-CA P2P Axum routing; reuses existing REST/HTMX/JSON middleware; small focused workspace                                                  | Inherits `hyperium/h3` QPACK/frame-panic hardening surface; small maintainer bus factor (4 contributors); not directly dialable from stock browsers without a local proxy or WebTransport bridge |
| **`octoii-iroh-h3`**                              | `0.4.0` (Nov 25, 2026; 431 SLoC)               | MIT              | `iroh-h3` 0.4.0 fork + **RFC 9220 Extended CONNECT**                        | Enables WebSocket/tunnel bootstrapping over HTTP/3 streams on Iroh                                                                                     | Drops optional HTTP/3 datagram module (coupled to upstream `h3` crate identity); tied to `octoii-net` / `octoii-h3` package forks                                                                |
| **`iroh-roq` + `callme`**                         | `0.1.0` (Feb 2025; ~500 SLoC, MSRV 1.81)       | MIT / Apache-2.0 | `draft-ietf-avtcore-rtp-over-quic-14` (Experimental WGLC, expired Sep 2025) | Minimal RTP/RTCP-over-QUIC mapping; leverages QUIC congestion/loss state to cut RTCP overhead; cross-platform desktop + Android demo via `cpal` + Opus | Stale pre-Iroh-1.0 dependency graph (needs porting to Iroh `1.5`–`1.7` + `noq`); no native browser WebRTC/WebTransport interop; IETF RoQ draft stalled compared to MoQ                           |

## 2. Design Trade-Offs & Failure Modes

### `iroh-h3-axum`: Reusing Axum Without Public Infrastructure

- **Eliminates reverse-proxy & TLS cert plumbing for private tools**: For `Id`, `Fleet`, and homelab admin UIs, exposing an Axum router over `iroh-h3-axum` replaces dynamic DNS, port forwarding, and Let's Encrypt cert renewal with Iroh `NodeId` identity and built-in hole punching + relay fallback.
- **Inherited `hyperium/h3` DoS surface**: Because `iroh-h3` bridges directly into `hyperium/h3`, any QPACK header-accordion memory amplification or malformed-frame panic in `h3` propagates to P2P peers. Peers MUST still be gated by an explicit `NodeId` allowlist (or capability token) at the Iroh ALPN accept boundary before handing connections to `h3` (see `./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md`).
- **Datagram & Extended CONNECT fragmentation**: As `octoii-iroh-h3` highlights, HTTP/3 datagrams (`RFC 9297`) and Extended CONNECT (`RFC 9220`) sit awkwardly across upstream `h3` crate boundaries; if an app needs unreliable datagrams plus WebSockets over Iroh, `web-transport-iroh` (`moq-dev`) or raw Iroh QUIC datagrams + streams avoids double-framing overhead.

### `iroh-roq` vs. `moq-dev` & WebRTC for Real-Time Media

- **Why RoQ appealed**: `draft-ietf-avtcore-rtp-over-quic-14` maps RTP/RTCP packets onto QUIC streams or datagrams while reusing QUIC's built-in congestion control and loss telemetry instead of duplicating RTCP feedback loops ([draft-ietf-avtcore-rtp-over-quic-14](https://datatracker.ietf.org/doc/html/draft-ietf-avtcore-rtp-over-quic-14)).
- **Why `iroh-roq` is risky as a production dependency in late 2026**: `iroh-roq 0.1.0` has not tracked Iroh's `1.0`–`1.7` API stabilization (`noq`, `X25519MLKEM768` default PQ key exchange, relay v3), and browsers do not expose raw RoQ. For native-to-native Rust/Android voice (`callme`-style), porting its ~500 SLoC onto Iroh `1.7+` is trivial, but for browser + native streaming (such as Discord Activity/LAN video or `ROC Arcade` spectator streams), **MoQ over `web-transport-iroh`** or WebRTC (`str0m`/`libdatachannel`) avoids an ecosystem dead end.

## 3. Cross-Platform, Wasm & Android Implications

- **Android (`Id` & `callme` pattern)**: Both `iroh-h3` and `iroh-roq` run natively in Rust on Android (via UniFFI or JNI), inheriting Iroh's automatic Wi-Fi/cellular path migration and relay fallback without requiring Android apps to trust custom self-signed TLS CAs.
- **Browser / Wasm limitation**: Standard browsers cannot dial Iroh ALPNs directly over raw UDP; `iroh-h3-axum` serves native Rust/CLI/mobile clients (or a localhost loopback bridge for browser UIs), whereas direct browser-to-Iroh connectivity requires WebTransport/relay bridging (`./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md`).

## 4. Concrete Relevance to `Id`, `Fleet`, and `Launchpad`

1. **P2P Axum Admin & Control Plane for `Id` and `Fleet`**: Pilot `iroh-h3-axum` `0.5.0` behind an explicit `NodeId` allowlist to expose `Id`'s existing Axum HTTP routes over Iroh P2P—giving CLI, desktop, and Android clients zero-config remote access without opening firewall ports or managing TLS certificates.
2. **Enforce strict Iroh `>= 1.7` PQ floor & `h3` bounds**: Require post-quantum `X25519MLKEM768` (Iroh Dec 2026 default) and cap concurrent streams / QPACK header table sizes on any `iroh-h3` listener.
3. **Skip adopting `iroh-roq 0.1.0` as-is**: Treat `iroh-roq` / `callme` as a 500-SLoC reference pattern for native Opus-over-QUIC voice, but standardize browser-facing real-time media on `web-transport-iroh` / MoQ or `str0m`.

## 5. Related Catalog Notes

- [Hyperium `h3` (2025–2026): QPACK Header Accordions, Frame Panics & WebTransport Gaps](./hyperium-h3-2025-2026-rust-http3-qpack-header-accordions-dos-frame-panics-and-h3-webtransport-gaps-vs-quiche-neqo-and-wtransport-for-id-and-fleet-2026.md)
- [Iroh `1.5`–`1.7`: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh `1.0` & `iroh-blobs` `0.90`–`1.0`: `irpc`, Connection Pool & Modular Protocols (2026)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [`moq-dev` WebTransport Workspace (`web-transport-iroh`, `noq`, `qmux`) vs. `wtransport` (2026)](./moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026.md)
- [`wtransport` `0.6`–`0.7.2`: Rust WebTransport over HTTP/3 & Browser-to-Rust Streams (2026)](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [WebXDC Realtime Iroh Channels & Broadcast Privacy Semantics (2026)](./webxdc-realtime-iroh-channels-and-broadcast-privacy-semantics-2026.md)
- [`libdatachannel` `0.24`–`0.25.0` vs. `str0m`, `dimpl`, Iroh & WebTransport (2026)](./libdatachannel-024-to-0250-2025-2026-mpl2-cpp17-webrtc-datachannels-libjuice-usrsctp-memory-safety-and-vs-str0m-dimpl-iroh-and-webtransport-for-id-fleet-and-roc-arcade-2026.md)
