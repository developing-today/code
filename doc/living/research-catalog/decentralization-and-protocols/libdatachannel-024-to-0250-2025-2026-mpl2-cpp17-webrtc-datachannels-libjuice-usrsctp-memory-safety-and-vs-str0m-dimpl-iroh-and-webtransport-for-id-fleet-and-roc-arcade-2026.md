# `libdatachannel` `0.24.0`–`0.25.0` (Dec 2025 – Dec 2026): MPL-2.0 C++17 WebRTC DataChannels, `libjuice`/`usrsctp` Stack, Memory-Safety Hardening & Trade-Offs vs. `str0m`, `iroh`, and WebTransport

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Status**: Starter draft (verified against primary `paullouisageneau/libdatachannel` releases, distro advisories, and issue tracker through December 28, 2026)
- **Tracking**: Refs #20785
- **Last Verified**: 2026-12-28

## Executive Summary

**`libdatachannel`** is a standalone **MPL-2.0** C++17 implementation of WebRTC DataChannels (`RFC 8831`), WebRTC Media Transport (`RFC 8834`), and WebSockets (`RFC 6455`) with a flat C API, targeting Linux, Android, macOS, iOS, FreeBSD, and Windows. Between December 2025 and December 2026, it advanced from **`v0.24.0`** (Dec 29, 2025) through **`v0.24.9`** (late Nov 2026) to **`v0.25.0`** (mid-Dec 2026), remaining the default lightweight native WebRTC dependency for **Godot `webrtc-native`** (`0.24.6` + `mbedTLS 3.6.7`), **OBS Studio**, and **WebTorrent** (`libtorrent` v2.1.1 native bindings).

For `developing-today/code` (`id`, `fleet`, `launchpad`, and ROC Arcade), `libdatachannel` is the primary C/C++ alternative when a non-browser peer must speak **browser-compatible WebRTC DataChannels** without embedding Chromium's multi-hundred-megabyte `libwebrtc`. However, its 2026 security and reliability record—including RTP/RTCP size-check vulnerabilities (`v0.24.2` / `SLFS-SA-13.0-008`), a WebSocket close-while-sending use-after-free (`v0.24.9`), `usrsctp`-adjacent memory leaks (`#1665`), SCTP stream-ID reuse races (`#1661`), lack of SCTP `I-DATA` interleaving (`#1595`), and internal thread-pool callback races—sharply highlights why **pure-Rust sans-I/O `str0m` + `dimpl`** (for WebRTC) and **`iroh 1.x` / WebTransport** (for native-to-native and modern browser-to-server P2P) are stronger primary bets for Rust-first services.

## 1. Architecture, Standards Coverage & Pluggable Backends

`libdatachannel` (relicensed from LGPLv2.1+ to **MPL-2.0** in `v0.18`) implements the JSEP bundle-only WebRTC stack (`RFC 8829`, `RFC 8843`) where SRTP/SRTCP (`RFC 8834`, `RFC 5761`) and SCTP-over-DTLS (`RFC 8831`, `RFC 8841`, `RFC 8261`) multiplex onto a single ICE component (`RFC 8445`, STUN `RFC 8489`, TURN `RFC 8656`, Trickle ICE `RFC 8838`, IPv6 `RFC 8835`, mDNS ICE candidates):

- **Pluggable Crypto / DTLS Backends**: Compiles against **OpenSSL**, **GnuTLS**, or **Mbed TLS** (e.g., `mbedTLS 3.6.7` in Godot `webrtc-native`). DTLS uses ECDSA or RSA keys (`RFC 8827`) with DTLS-SRTP key derivation (`RFC 5764`).
- **Pluggable ICE Backends**: Uses the author's lightweight **`libjuice`** (default submodule, supporting single-UDP-port connection multiplexing) or **`libnice`**.
- **SCTP & Media Submodules**: Embeds **`usrsctp`** for DataChannel transport and optional **`libsrtp2`** for media (media and WebSocket support can both be disabled at compile time to shrink binary footprint).
- **Bindings Ecosystem**: Flat C API enables wrappers including `datachannel-rs` (Rust), `node-datachannel` (Node.js), `datachannel-wasm` (browser-compatible wrapper), `datachannel-native` (Android/iOS/macOS), and `godotengine/webrtc-native` (GDExtension).

## 2. 2025–2026 Release & Hardening Timeline (`v0.24.0` to `v0.25.0`)

| Release                 | Timing                        | Key Security, Stability & Platform Changes                                                                                                                                                                                                          |
| :---------------------- | :---------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.24.0`–`v0.24.1`** | Dec 2025 – Mar 2026           | `0.24` ABI line baseline across Linux distros and vcpkg                                                                                                                                                                                             |
| **`v0.24.2`**           | Apr 2026 (`SLFS-SA-13.0-008`) | **Security fix**: added missing size checks in RTP/RTCP packet processing (NULL deref / potential memory corruption affecting OBS Studio); fixed buffer alignment in `SctpTransport::sendReset()` and ICE candidate destruction race with `libnice` |
| **`v0.24.6`**           | Sep 2026                      | Adopted by `godotengine/webrtc-native` (Sep 30, 2026) paired with `mbedTLS 3.6.7` for Godot 4.3+ GDExtension                                                                                                                                        |
| **`v0.24.7`–`v0.24.8`** | Nov 2026                      | Maintenance fixes; Clang GNU driver Windows build fixes                                                                                                                                                                                             |
| **`v0.24.9`**           | Late Nov 2026                 | **Security/stability fix**: resolved use-after-free when WebSocket sends while closing; serialized `PeerConnection::initSctpTransport()`; fixed race exception in `setRemoteDescription`                                                            |
| **`v0.25.0`**           | Mid-Dec 2026                  | New `0.25` SONAME (`libdatachannel.so.0.25`); safe methods to access RTP extension header & body; `NOMINMAX` across Windows compilers; prebuilt Windows MSVC (`x64`/`x86`/`arm64`) binaries                                                         |

## 3. Observed 2026 Failure Modes & Operational Sharp Edges

Upstream issues filed against `v0.24.x` through November 2026 surface concrete production hazards when using `libdatachannel` for P2P messaging or game netplay:

1. **Memory Safety in C/C++ Submodules**: Beyond `v0.24.2`'s RTP/RTCP bounds checks and `v0.24.9`'s WebSocket UAF, an active `usrsctp`-adjacent memory leak was reported in `v0.24.7` ([`#1665`](https://github.com/paullouisageneau/libdatachannel/issues), Nov 21, 2026). Because `usrsctp` is a C port of the FreeBSD kernel SCTP stack, it carries ongoing C memory-safety exposure on untrusted peer traffic.
2. **SCTP Stream-ID Reuse & Head-of-Line Blocking**: Rapidly closing and opening DataChannels can reuse an SCTP stream ID before the remote peer completes reset (`#1661`, Nov 16, 2026: `"Got open message on already used stream"`). Furthermore, SCTP `ndata` / `I-DATA` message interleaving is still not enabled (`#1595`, Jun 17, 2026), so large DataChannel messages can stall smaller latency-sensitive control messages on the same association.
3. **Callback & ThreadPool Races**: Unlike sans-I/O engines, `libdatachannel` dispatches callbacks from an internal `ThreadPool`. Issues include `rtcCreateDataChannel` vs. `rtcSetOpenCallback`/`rtcSetMessageCallback` registration races (`#1508`), shutdown crashes in `ThreadPool` (`#1462`), and fixed thread-pool sizing (`#1493`).
4. **Lossy-Link Setup Latency & Backend Quirks**: A fixed 1-second initial DTLS retransmission timeout dominates connection setup on lossy mobile links (`#1635`, Sep 13, 2026); `TransportPolicy::Relay` regressions (`#1587`) and `MBEDTLS_ERR_SSL_FEATURE_UNAVAILABLE` errors against Firefox local SDP Answers (`#1520`) require explicit integration testing per TLS backend.

## 4. Comparative Matrix: `libdatachannel` vs. `str0m`, `iroh`, and WebTransport

| Transport / Library                      | Language & License             | Browser Interop                                               | I/O & Concurrency Model                                                 | Memory Safety & PQ Readiness                                                             | Best Fit in `developing-today/code`                                                             |
| :--------------------------------------- | :----------------------------- | :------------------------------------------------------------ | :---------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------- |
| **`libdatachannel` (`0.25.0`)**          | C++17 / C API (**MPL-2.0**)    | Full WebRTC DataChannels + Media (Chrome, Firefox, Safari)    | Internal `ThreadPool` + callbacks (`libjuice`/`usrsctp`)                | C/C++ (`usrsctp`, OpenSSL/MbedTLS); no native PQ DTLS yet                                | C/C++/Godot/Zig native peers needing lightweight browser WebRTC without `libwebrtc`             |
| **`str0m` (`0.25.0`) + `dimpl`**         | Pure Rust (**MIT**)            | Full WebRTC (SFU-first; also DataChannels)                    | **Sans-I/O** (`&mut self`, zero internal threads/locks, external clock) | Memory-safe Rust; `dimpl` adds `#![forbid(unsafe_code)]` DTLS 1.2/1.3 + `X25519MLKEM768` | Rust services (`id`, ROC Arcade rollback/WebRTC bridges) needing deterministic testing & safety |
| **`iroh` (`1.5`–`1.7` / `noq`)**         | Pure Rust (**MIT/Apache-2.0**) | Via WebTransport / relay bridge (not native browser raw QUIC) | Async QUIC + hole-punching + relays                                     | Memory-safe Rust; hybrid PQ `X25519MLKEM768` & Relay v3                                  | Primary native-to-native P2P transport for `id`, `fleet`, and `launchpad`                       |
| **WebTransport (`wtransport` / HTTP/3)** | Rust / Browser standard        | Native in Chromium, Firefox, Safari 26.4+                     | Client-server HTTP/3 streams + datagrams (no P2P ICE)                   | TLS 1.3 + PQ key exchange via `rustls`                                                   | Browser-to-edge/server (`id` web, Cloudflare edge) where P2P ICE isn't required                 |

## 5. Recommendations for `developing-today/code` (`id`, `fleet`, `launchpad`, ROC Arcade)

1. **Prefer `iroh` (Native P2P) and `str0m` + `dimpl` (Rust WebRTC) Over `libdatachannel`**: For Rust codebases in `id`, `fleet`, and ROC Arcade hosts, `str0m`'s sans-I/O `&mut self` state machine and `dimpl`'s `#![forbid(unsafe_code)]` DTLS eliminate `libdatachannel`'s `ThreadPool` races and `usrsctp`/C++ memory-safety liabilities.
2. **Where `libdatachannel` Still Wins**: Use `libdatachannel >= 0.25.0` only when bridging C/C++/Zig/Godot native tools to browser WebRTC peers where pulling in Rust or Chromium `libwebrtc` is impractical (e.g., Godot `webrtc-native` prototypes or C-ABI ROC Arcade experimental hosts).
3. **Mandatory Pinning & Build Hardening**: If `libdatachannel` is ever packaged via Nix or vcpkg, enforce **`>= 0.25.0`** (clearing `v0.24.2` `SLFS-SA-13.0-008` and `v0.24.9` WebSocket UAF), disable media/WebSocket modules if unused (`NO_MEDIA=1`, `NO_WEBSOCKET=1`), avoid rapid DataChannel open/close churn (`#1661`), and chunk large payloads below SCTP HoL thresholds (`#1595`).

## Related Catalog Entries

- [Rust Sans-I/O WebRTC (Late 2026): `webrtc-rs` `0.21` `rtc-core` vs. `str0m` + `dimpl` DTLS](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)
- [`dimpl` (2026): Pure-Rust Sans-I/O DTLS 1.2/1.3, `#![forbid(unsafe_code)]`, `X25519MLKEM768` & DTLS-SRTP](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md)
- [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [Iroh 1.5–1.7: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`wtransport` 0.6–0.7.2 (2025–2026): Rust WebTransport over HTTP/3 & Browser-to-Rust Streams](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [WebTransport over HTTP/3 (draft-17), Safari 26.4 & MoQT (draft-23) vs. WHIP (`RFC 9725`)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- [Holochain 0.6–0.7 & Kitsune2 (2025–2026): `tx5` WebRTC-to-Iroh Migration & CAL-1.0 License](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)

## Sources

- [`paullouisageneau/libdatachannel` GitHub Repository (MPL-2.0, RFC stack, backends & bindings)](https://github.com/paullouisageneau/libdatachannel)
- [`paullouisageneau/libdatachannel` Releases (`v0.24.x`)](https://github.com/paullouisageneau/libdatachannel/releases)
- [`paullouisageneau/libdatachannel` Issue Tracker (`#1665` `usrsctp` leak, `#1661` stream reuse, `#1635` DTLS RTO, `#1595` `I-DATA`, `#1508` callback race)](https://github.com/paullouisageneau/libdatachannel/issues)
- [vcpkg Port History (`libdatachannel` `0.24.2`–`0.25.0`, Dec 15, 2026)](https://vcpkg.roundtrip.dev/ports/libdatachannel)
- [openSUSE Tumbleweed Package `libdatachannel0_25-0.25.0` (Dec 22, 2026; `0.24.9` UAF & `0.25.0` changelog)](https://opensuse.pkgs.org/tumbleweed/opensuse-oss-aarch64/libdatachannel0_25-0.25.0-1.1.aarch64.rpm.html)
- [SLFS Security Advisory `SLFS-SA-13.0-008` (`libdatachannel` `0.24.1` -> `0.24.2` RTP/RTCP bounds checks, Apr 2026)](https://github.com/glfs-book/slfs/issues/620)
- [`godotengine/webrtc-native` Releases (`libdatachannel 0.24.6` + `mbedTLS 3.6.7`, Sep 30, 2026)](https://github.com/godotengine/webrtc-native/releases)
- [`str0m` `0.25.0` Crate Documentation (Nov 3, 2026; Sans-I/O Rust WebRTC)](https://docs.rs/crate/str0m/latest)
