# Cloudflare `quiche` `0.26.0`–`0.30.2` (Jun–Dec 2026): Boring 5 Post-Quantum Defaults, Zero-Copy `BufFactory` Datagrams, HTTP/3 DoS Hardening, and C FFI Security Fixes (2026)

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md](./cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md)
- **Related Program**: Research Library (`#20785`), Cloudflare edge / HTTP/3 / QUIC transport evaluation
- **Last Verified**: 2026-12-23

## 1. Executive Summary

**Cloudflare `quiche`** (`cloudflare/quiche`) is Cloudflare's production sans-I/O Rust implementation of **QUIC (RFC 9000)** and **HTTP/3 (RFC 9114)** with an optional C FFI (`ffi` feature). Whereas [Quinn (`quinn-rs`)](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) dominates pure-Rust async ecosystems (`iroh`, `tokio`, `rustls`), `quiche` powers Cloudflare's global edge and pairs Rust state machines with **BoringSSL** (`boring` crate).

Across **`0.26.0`** through **`0.30.2`** (June–December 2026), `quiche` removed `openssl`/vendored BoringSSL in favor of `boringssl-boring-crate`, raised MSRV to **Rust 1.88**, switched fresh dependency resolution to **Boring 5 (enabling post-quantum TLS groups by default)**, overhauled zero-copy `BufFactory` for QUIC DATAGRAMs, fixed two C FFI use-after-free bugs, and hardened HTTP/3 frame and `PathEvent` parsing against memory-exhaustion DoS ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)).

## 2. Release Progression (`0.26.0` → `0.30.2`, Jun–Dec 2026)

All details below are verified directly from the upstream release notes ([cloudflare/quiche Releases](https://github.com/cloudflare/quiche/releases)):

| Version | Date | Key Changes, Breaking APIs & Security Fixes |
| :--- | :--- | :--- |
| **`0.26.0` – `0.26.1`** | 2026-06-18 | Added `custom-client-dcid` feature (`connect_with_dcid`); fixed lost flow-control credit and `RESET_STREAM` retransmissions; fixed CUBIC getting stuck at min cwnd during app-limited small packet trains (`0.26.1`). |
| **`0.28.0`** *(replaces yanked `0.27.0`)* | 2026-06-18 | Zero-copy `BufFactory` extended to QUIC DATAGRAMs (`dgram_send_buf`/`dgram_recv_buf` replacing `*_vec`); added `bytes::BufMut` receive APIs (`stream_recv_buf`, `h3::Connection::recv_body_buf`); enabled CUBIC idle-restart fix by default; updated `qlog` schemas. |
| **`0.29.0` – `0.29.1`** | 2026-06-18 | **Breaking**: removed `openssl` and `boringssl-vendored` features (default TLS backend is `boringssl-boring-crate`); **MSRV raised to Rust 1.88**; `Stats`/`PathStats`/`h3::Stats` marked `#[non_exhaustive]`. Added `Stats::amplification_limited_count` and `PathStats::dgram_lost`; fixed PTO/bandwidth overflow bugs and HTTP/3 half-closed stream leaks. |
| **`0.29.2`** | 2026-06-19 | **Security (C FFI only, disabled by default)**: fixed two use-after-free bugs in `quiche_connection_id_iter_next()` and `quiche_conn_retired_scid_next()` (removed and replaced by `quiche_conn_retired_scid_iter()`). Fixed stream send-buffer accounting drift across retransmissions and resets. |
| **`0.29.3`** | 2026-07-14 | **Security**: bounded `PathEvent` queue against authenticated source-port churn DoS; hardened HTTP/3 frame parsing with incremental buffer allocation and zero-buffering skip of unknown frames; enforced RFC 9114's 32-byte per-field overhead and added a **32 KiB default `SETTINGS_MAX_FIELD_SECTION_SIZE`** (plus 256-byte default `PRIORITY_UPDATE` cap). |
| **`0.30.0`** | 2026-09-17 | **Breaking**: `boring` range updated to `>=4.19,<6` (fresh installs pull **Boring 5**, enabling **post-quantum key-exchange groups by default**, which can split `ClientHello` across multiple Initial packets—tunable via `Config::set_curves_list()`); `PathEvent` marked `#[non_exhaustive]` with `PmtuUpdated`; static C builds linking `libquiche.a` must link the C++ runtime. Added `Connection::stream_readable_len()`; fixed zero-length non-FIN `STREAM` flow-control double counting; updated `intrusive-collections` to `0.10.3` for UB/atomic-link fixes. |
| **`0.30.1` – `0.30.2`** | Nov 10 – Dec 2026 | `0.30.1`: added `Config::set_max_outstanding_sent_packets()` (default **22,000**), `congestion_window_unchecked`, and RFC 9297 `h3::WireErrorCode::DatagramError`; fixed `h3::Connection::poll()` masking `Event::Reset` as `Event::Data`. `0.30.2` (Dec 2026): fixed **connection migration and stream completion stalls**, improved packet pacing/loss recovery, and fixed 32-bit congestion-control overflows. |

## 3. Architectural Trade-Offs: `quiche` vs. `quinn-rs`

- **Sans-I/O & Zero-Copy**: `quiche` is strictly sans-I/O with custom `BufFactory` ownership for both streams and RFC 9297 datagrams, making it ideal for custom `io_uring`/DPDK/Cloudflare edge event loops or C/C++ embedding.
- **BoringSSL vs. `rustls` & Wasm/Android Portability**: Because `quiche` requires BoringSSL (and static C consumers now must link a C++ runtime under Boring 5), cross-compiling for Nix/Android/Wasm is heavier than pure-Rust [Quinn (`quinn-rs`)](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md) + `rustls` used by [Iroh `1.0`](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md).
- **Post-Quantum Multi-Packet `ClientHello` Watchout**: `quiche 0.30.0`'s Boring 5 default mirrors what `id` and `fleet` will face across all PQ-enabled QUIC stacks: larger PQ `ClientHello` payloads split across multiple Initial packets interact subtly with UDP path MTU, anti-amplification limits, and middlebox packet-reordering—making `Config::set_curves_list()` and `Stats::amplification_limited_count` essential diagnostics.

## 4. Cross-References

- Starter draft: [cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md](./cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md)
- Related QUIC & HTTP/3 studies:
  - [Quinn (`quinn-rs`) QUIC Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [QUIC GSO/GRO, ECN & Multipath Tuning in Rust](./quic-gso-gro-ecn-and-multipath-tuning-in-rust-starter.md)
  - [HTTP/3, WebTransport, MASQUE & Multipath QUIC](../protocols-standards/http3-webtransport-masque-multipath-quic-2026.md)
