# ZeroMQ `4.3.5` (ZMTP `3.1`, CurveZMQ) & NNG `1.12` -> `2.0.0-rc2` (2025–2026): Brokerless Scalability Protocols, DTLS `1.3`, `anng` Async Rust, and Trade-Offs vs. NATS, Zenoh & Iroh for `fleet`, `super`, and `id`

- **Catalog Lane**: `decentralization-and-protocols` (Research Library Lane 2)
- **Last Researched**: `2027-01-01` (`next_refresh_at`: `2027-07-01`)
- **Primary Targets**: `fleet`, `super`, `id`, `launchpad`
- **Related Issues**: `Refs #20785`
- **Related Catalog Entries**:
  - [async-nats 0.45–0.53 & 2027 NATS Release Policy](./async-nats-045-to-053-orbit-rs-cargo-feature-unification-and-2027-nats-release-policy-for-fleet-and-super-2026.md)
  - [Eclipse Zenoh 1.5–1.7: Rust Pub/Sub, Queryables, SHM & QUIC](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
  - [Eclipse Zenoh SHM & QUIC vs. NATS for Fleet & Homelab](./eclipse-zenoh-shm-and-quic-vs-nats-for-fleet-and-homelab.md)
  - [Iroh 1.0 & iroh-blobs 0.90–1.0: irpc Connection Pool & Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Noise Protocol, snow (Rust) & PQNoise ML-KEM](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
  - [Cap'n Proto Rust 0.25.6 & Cap'n Web vs. gRPC & Iroh RPC](./capnp-rust-0256-and-capnweb-vs-grpc-and-iroh-rpc-for-id-fleet-and-cloudflare-2026.md)
  - [IETF WebTransport over HTTP/3 Draft-17](./ietf-webtransport-over-http3-draft-17-nov-2026-multiplexed-streams-http-datagrams-wt-protocol-negotiation-and-pooling-2026.md)
  - [IETF X-Wing Draft-11 & HPKE RFC 9180 Hybrid KEM](./ietf-x-wing-draft-11-and-hpke-rfc9180-ml-kem-768-x25519-hybrid-kem-mal-bind-seed-rules-and-rust-hpke-for-id-and-fleet-2026.md)

---

## 1. Executive Summary

**ZeroMQ** (`libzmq`) and **NNG** (_nanomsg-next-generation_) represent the two major lineages of **brokerless socket-level messaging middleware** designed to embed topology patterns (`REQ`/`REP`, `PUB`/`SUB`, `PUSH`/`PULL`, `PAIR`, plus `SURVEYOR`/`RESPONDENT` and `BUS` in NNG) directly inside application processes without a central message broker.

As of late 2026, the two ecosystems have diverged sharply in maintenance velocity, transport modernization, and Rust ergonomics:

- **ZeroMQ (`libzmq` `4.3.5`, MPL-2.0)** completed its multi-year relicensing from LGPL-3.0+ (with static-linking exception) to **MPL-2.0** in `4.3.5` (October 9, 2023), while `4.3.6` remains unreleased on `master` (`zeromq/libzmq`). Its wire protocol (**ZMTP/3.1**, RFC 37) and transport security (**CurveZMQ**, RFC 26 — Curve25519 + XSalsa20-Poly1305) are mature but architecturally frozen: no native QUIC, no post-quantum hybrid KEX (unlike RFC 10024 TLS 1.3), and classic sockets remain **not thread-safe** while thread-safe `CLIENT`/`SERVER`/`PEER`/`RADIO`/`DISH` sockets remain gated behind unstable `DRAFT` builds.
- **NNG (`v1.12.x` stable; `2.0.0-rc2` active in 2026, MIT)** has modernized aggressively under Garrett D'Amore: `v1.12.1` (Aug 2026) backported HTTP path-escape and WebSocket sender-allocation security fixes, while **NNG 2.0** adds native **UDP**, **DTLS 1.3 / 1.2**, **TLS 1.3 + TLS PSK** (OpenSSL, WolfSSL, mbedTLS), **`AF_UNIX` by default on Windows**, **Linux `systemd` socket activation (`NNG_OPT_LISTEN_FD`)**, **HTTP over UDS**, **protocol-level socket stats (`nng_stats_get`)**, and **user-definable memory allocators**, while dropping legacy `nanomsg` compatibility and ZeroTier. On the Rust side, **`anng`** (`0.1.3+`, maintained by `jonhoo` and `flxo`) provides safe, native `async` bindings built directly on NNG's `nng_aio` completion engine.
- **Bottom Line for `fleet` / `super` / `id`**: Neither ZeroMQ nor NNG should replace **NATS** (clustered JetStream persistence, leaf nodes, multi-tenant auth), **Eclipse Zenoh** (pure-Rust zero-copy SHM + QUIC + queryables), or **Iroh** (QUIC NAT traversal + verifiable BLAKE3 sync) as a primary fabric. However, **NNG 2.0 + `anng`** is a strong lightweight choice for **local IPC (`AF_UNIX` / inproc) and embedded C/Rust FFI control planes** (e.g., sidecar/daemon bridges or edge IoT gateways like NanoMQ), whereas **ZeroMQ (`libzmq`)** should be treated as a **legacy interop target only** (e.g., Jupyter kernels, legacy scientific/trading tools).

---

## 2. Architecture, Wire Protocols & History

### 2.1 ZeroMQ (`libzmq`, ZMTP/3.1, CurveZMQ)

Originally created by Pieter Hintjens and Martin Sustrik (iMatix), ZeroMQ abstracts TCP, IPC (`AF_UNIX`), `inproc`, PGM/EPGM, NORM, and experimental WebSocket (`ZMQ_WSS_*`) behind POSIX-like sockets backed by background C++ I/O threads (`zmq_ctx_t`):

- **ZMTP/3.1 ([RFC 37](https://rfc.zeromq.org/spec/37/))**: Connection lifecycle consists of a fixed **64-octet greeting** (signature, version, 20-byte ASCII security mechanism such as `NULL`, `PLAIN`, or `CURVE`, `as-server` flag, 31 zero filler bytes), a SASL-style **security handshake** of 1+ commands, a `READY` metadata exchange (`Socket-Type`, `Identity`, `Resource` multiplexing added in 3.1), and length-prefixed **multipart message frames** with a `MORE` flag. Note that the ZMTP specification itself is licensed under **GPLv3** even though `libzmq` 4.3.5 is **MPL-2.0**.
- **CurveZMQ ([RFC 26](https://rfc.zeromq.org/spec/26/))**: Modeled on Daniel J. Bernstein's CurveCP, CurveZMQ uses four Curve25519 keypairs — long-term `(C, S)` and per-connection transient `(C', S')` — with 24-byte nonces (`CurveZMQHELLO---`, etc.) and NaCl `crypto_box` (XSalsa20-Poly1305) via `libsodium` or embedded TweetNaCl. Clients must know the server's public key `S` out-of-band; a 200-octet `HELLO` carries 70 zero bytes of anti-amplification padding, followed by `WELCOME` (server cookie + `S'`), `INITIATE`, and `READY`. Authorization hooks out-of-band via **ZAP** (ZeroMQ Authentication Protocol, RFC 27) over `inproc://zeromq.zap.01`.
- **Socket Thread-Safety Split**: Classic ZeroMQ sockets (`REQ`, `REP`, `DEALER`, `ROUTER`, `PUB`, `SUB`, `XPUB`, `XSUB`, `PUSH`, `PULL`, `PAIR`) are **strictly single-threaded** (must not be shared across OS threads without a full memory barrier/migration). Thread-safe sockets (`CLIENT`, `SERVER`, `RADIO`, `DISH`, `SCATTER`, `GATHER`, `PEER`, `CHANNEL`) were introduced years ago as `DRAFT` APIs and remain excluded from default stable distro builds.

### 2.2 NNG (Nanomsg Next Generation & Scalability Protocols)

After Martin Sustrik left ZeroMQ to write `nanomsg` (seeking cleaner C modularity and IETF-style Scalability Protocol separation), Garrett D'Amore rewrote the architecture from scratch in **NNG** (`nanomsg/nng`, pure C, MIT-licensed):

- **Thread-Safe Sockets & Async I/O (`nng_aio`)**: Every NNG socket is thread-safe by default and decouples **protocol state machines** (`req0`, `rep0`, `pub0`, `sub0`, `push0`, `pull0`, `pair0`, `pair1`, `surveyor0`, `respondent0`, `bus0`) from **transports** (`inproc`, `ipc`/`AF_UNIX`, `tcp`, `tls+tcp`, `ws`, `wss`, `udp`, `dtls+udp`, `fd` socketpair). Concurrency is driven by a completion-based `nng_aio` reactor and `nng_ctx` (protocol contexts) so thousands of concurrent `REQ`/`REP` state machines can multiplex over a single socket without creating one socket per worker.
- **Standard Transport Security (TLS 1.3 / DTLS 1.3)**: Rather than inventing a bespoke crypto handshake like CurveZMQ, NNG delegates transport encryption to **TLS 1.3 / 1.2** and (in 2.0) **DTLS 1.3 / 1.2** via pluggable backends (**mbedTLS**, **OpenSSL**, **WolfSSL**), including **TLS PSK** support and WebSocket HTTP redirect handling (`NNG_OPT_WS_FOLLOW_REDIRECTS`).
- **Ecosystem Adoption**: NNG underpins **NanoMQ** (a high-performance C edge MQTT 5.0 broker with brokerless bridging and MQTT-over-QUIC extensions, [EMQX 2026 Broker Comparison](https://www.emqx.com/en/blog/a-comprehensive-comparison-of-open-source-mqtt-brokers-in-2023)) and **`nanonext`** (R's high-throughput concurrency/HTTP/WebSocket toolkit, Debian/CRAN `1.9.0+` in 2026).

---

## 3. Comparative Matrix: ZeroMQ vs. NNG vs. NATS vs. Zenoh vs. Iroh

| Dimension                 | ZeroMQ (`libzmq 4.3.5`)                                          | NNG (`1.12` / `2.0.0-rc2`)                                          | NATS (`2.x` + `async-nats`)            | Eclipse Zenoh (`1.5–1.7`)                      | Iroh (`1.0`)                                  |
| ------------------------- | ---------------------------------------------------------------- | ------------------------------------------------------------------- | -------------------------------------- | ---------------------------------------------- | --------------------------------------------- |
| **Language & License**    | C++ (`MPL-2.0`; ZMTP spec `GPLv3`)                               | C (`MIT`)                                                           | Go server / Rust client (`Apache-2.0`) | Rust + `zenoh-pico` C (`EPL-2.0`/`Apache-2.0`) | Rust (`MIT`/`Apache-2.0`)                     |
| **Topology**              | Brokerless P2P / DIY proxy                                       | Brokerless P2P / `nng_device`                                       | Brokered cluster + leaf nodes          | Brokerless P2P, routed, or peer-to-router      | P2P QUIC + DERP-like relays                   |
| **Thread-Safe Sockets**   | No (classic); `DRAFT`-only (`PEER`/`SERVER`)                     | Yes (native `nng_aio` + `nng_ctx`)                                  | Yes (async multiplexed)                | Yes (async Rust)                               | Yes (async Rust)                              |
| **Transports**            | TCP, IPC, `inproc`, PGM, NORM, DRAFT WS                          | TCP, TLS, IPC/`AF_UNIX`, `inproc`, WS/WSS, UDP, DTLS 1.3, `fd`      | TCP, TLS, WS, Leaf                     | TCP, TLS, QUIC, UDP, WS, **zero-copy SHM**     | **QUIC** (UDP hole punching + relay fallback) |
| **Transport Security**    | CurveZMQ (X25519 + XSalsa20-Poly1305); no PQ                     | TLS 1.3 / DTLS 1.3 + PSK (OpenSSL/WolfSSL/mbedTLS; inherits PQ TLS) | TLS 1.3 + NKeys / JWT                  | TLS 1.3 / QUIC TLS 1.3                         | QUIC TLS 1.3 + Ed25519 NodeIDs                |
| **Persistence / Streams** | None (RAM HWM queues only)                                       | None (in-memory queues only)                                        | **JetStream** (Raft replicated)        | Pluggable storage backends + Queryables        | Content-addressed `iroh-blobs` (BLAKE3)       |
| **Rust Ergonomics**       | `zmq` (FFI, blocking), `tmq`, `zeromq` (pure Rust, partial ZMTP) | **`anng`** (`0.1.3+`, safe async via `nng_aio`), `nng-rs`           | `async-nats` (1st-party pure Rust)     | Native pure Rust                               | Native pure Rust                              |
| **Browser / Wasm**        | Poor (TCP/C++ FFI; no native Wasm)                               | Partial via WS/WSS server (C lib not Wasm-native)                   | Native WS client                       | REST / WS bridge                               | Native WebTransport / Wasm roadmap            |

---

## 4. Security, Failure Modes & Operational Hazards

1. **Historical C/C++ Memory Safety Surface (`libzmq` & `nng`)**:
   - **`libzmq` [CVE-2019-13132](https://www.cve.org/CVERecord?id=CVE-2019-13132)**: Unauthenticated remote stack-buffer overflow -> RCE in `curve_server_t::process_initiate()` (`libzmq` `< 4.1.7` / `4.2.x < 4.3.2`). Because CurveZMQ requires the server's public key `S` to be distributed to clients, any attacker who knows `S` could complete `HELLO`/`WELCOME` and send an oversized `INITIATE` (> 513 bytes) to overflow the 416-byte stack buffer _before_ ZAP authentication ever ran ([CVE-2019-13132 Lab Analysis](https://github.com/dinosn/cve-2019-13132-lab)).
   - **NNG 2026 Security Hardening ([NNG Releases](https://github.com/nanomsg/nng/releases))**: `v1.12.1` and `2.0.0-rc2` patched HTTP directory-handler path traversal (`#2312`, `#2314`), malformed `Content-Length` acceptance (`#2316`), UTF-8 validator off-by-one (`#2315`), and WebSocket sender-controlled memory allocation DoS (`#2309`–`#2311`). Exposing NNG's embedded HTTP/WebSocket server directly to untrusted WAN traffic still carries C parser risk compared to memory-safe Rust proxies (Pingora/Hyper).
2. **CurveZMQ Post-Quantum & Handshake Gap**:
   - CurveZMQ hard-codes classical 256-bit Curve25519 (X25519) + XSalsa20-Poly1305 with **no negotiation for hybrid post-quantum KEX** (unlike TLS 1.3 `X25519MLKEM768`, [RFC 10024](https://www.zscaler.com/blogs/product-insights/future-proofing-enterprise-traffic-how-govern-and-inspect-post-quantum)). Recorded WAN CurveZMQ sessions are vulnerable to harvest-now-decrypt-later (HNDL). By contrast, NNG 2.0's OpenSSL/WolfSSL TLS 1.3 and DTLS 1.3 backends can inherit hybrid PQ TLS 1.3 directly once the underlying TLS library enables it.
3. **Silent Drops, High-Water Marks (HWM) & Slow-Joiner Syndrome**:
   - Both ZeroMQ and NNG `PUB`/`SUB` sockets drop messages silently when subscribers haven't completed TCP/handshake setup (_slow-joiner syndrome_) or when outbound HWM queues fill. Neither provides built-in durable replay, dead-letter queues, or consumer acks without building an application-layer reliability protocol (e.g., Lazy Pirate / Majordomo / Paranoid Pirate).
4. **NAT Traversal & Multi-Hop Reality**:
   - Both protocols assume routable endpoints (LAN, VPN, WireGuard, or static server IP). Unlike Iroh (QUIC hole-punching + relays) or WebRTC/ICE, neither ZeroMQ nor NNG traverses symmetric NATs on its own.

---

## 5. Benchmarks & Performance Notes (Verified vs. Vendor Claims)

- **Verified Third-Party / Peer-Reviewed Context**:
  - In Zenoh's published comparative benchmark ([Zenoh vs. MQTT, Kafka & DDS](https://zenoh.io/blog/2023-03-21-zenoh-vs-mqtt-kafka-dds/)), brokerless P2P Zenoh achieves **10 µs single-machine / 16 µs multi-machine** latency (`zenoh-pico` 5 µs / 13 µs) and up to **67 Gbps** throughput on 4 KB+ payloads, establishing the modern pure-Rust P2P baseline that ZeroMQ and NNG compete against.
  - A March 2026 IoT edge benchmark ([arXiv:2603.21600v1](https://arxiv.org/html/2603.21600v1)) highlights that modern evaluations increasingly center on **NATS (`async-nats`)**, **Zenoh**, and **MQTT 5.0 (NanoMQ/EMQX)** rather than `libzmq`, reflecting ZeroMQ's declining mindshare in new cloud-native and edge Rust deployments.
  - **Vendor / Maintainer Claims (Unverified Independently)**: NNG 2.0 release notes report _"less locking, fewer context switches"_ and removal of hot-path allocations/locks across `2.0.0-alpha` -> `rc2` ([NNG Discussion #2050](https://github.com/nanomsg/nng/discussions/2050), [NNG Releases](https://github.com/nanomsg/nng/releases)). Micro-benchmarks comparing ZeroMQ vs. NNG vs. Zenoh in Rust are highly sensitive to batching, `ZMQ_BUSY_POLL`, and async executor overhead; treat unvalidated Criterion loops skeptically.

---

## 6. Cross-Platform, Wasm & Android Implications

- **Rust Ecosystem**:
  - **ZeroMQ**: `zmq` crate wraps C++ `libzmq` (blocking API, C++ toolchain + `libsodium` build complexity, awkward with `tokio`). Pure-Rust `zeromq` (`zeromq-rs`) exists for basic `tokio` ZMTP interop but lags `libzmq` on CurveZMQ and edge cases.
  - **NNG**: **`anng`** (`0.1.3+`, [docs.rs/crate/anng](https://docs.rs/crate/anng/latest), co-authored by Jon Gjengset / `jonhoo` & `flxo`) maps NNG's `nng_aio` completions cleanly to Rust `Future`s with `bytes::Bytes`, avoiding thread-pool blocking while staying MIT-licensed and C-only (no C++ runtime).
- **Android**: Cross-compiling C-only NNG (`arm64-v8a`) is simpler than C++ `libzmq` + `libsodium`, and NNG 2.0's `AF_UNIX` + `fd` socketpair transports fit Android local IPC well. However, for mobile WAN links (roaming Wi-Fi <-> 5G), **TCP-based ZMTP/NNG stalls on IP changes**, whereas **QUIC (Iroh / Zenoh-QUIC)** migrates connections seamlessly.
- **Browser / Wasm**: Neither `libzmq` nor `nng` compiles cleanly to `wasm32-unknown-unknown` for browser clients. NNG's built-in `ws`/`wss` transport allows browser JavaScript to speak Scalability Protocol framing over WebSockets, but WebTransport (`HTTP/3`) and NATS-over-WS are cleaner browser targets.

---

## 7. Concrete Relevance & Actionable Ideas for Our Projects

1. **`fleet` & `super` (Control Plane & Local IPC)**:
   - **Do NOT adopt ZeroMQ** for new `fleet` or `super` services: `libzmq`'s stalled release cadence (`4.3.5` from 2023), non-thread-safe classic sockets, C++ FFI build overhead, and non-PQ CurveZMQ make it strictly inferior to **NATS** (for clustered durable messaging) and **Zenoh** (for pure-Rust zero-copy SHM / QUIC).
   - **Evaluate NNG 2.0 + `anng` only for narrow C/Rust local IPC bridges**: Where a lightweight MIT C library must talk `REQ`/`REP` or `PUB`/`SUB` over `AF_UNIX` (including Windows `AF_UNIX`) or `systemd` socket-activated FDs to a Rust daemon without pulling in a full broker or gRPC/HTTP2 stack, NNG 2.0 + `anng` is compact, thread-safe, and TLS 1.3 / DTLS 1.3 capable.
2. **`id` (P2P & Mobile/Browser Sync)**:
   - **Skip both ZeroMQ and NNG** for `id`'s WAN P2P transport: neither solves NAT traversal, mobile IP migration, or Wasm browser connectivity. Stay on **Iroh (QUIC)** + **Automerge/Willow/Keyhive** (or WebTransport for browsers).
3. **`launchpad` (Interop Adapters)**:
   - If `launchpad` needs to bridge external scientific/Jupyter/legacy ZeroMQ producers into `fleet`, isolate `libzmq` (or pure-Rust `zeromq-rs`) inside an unprivileged ingress adapter bound to localhost/VPN and immediately re-publish onto **NATS** or **Zenoh** rather than exposing CurveZMQ sockets to the public internet.

---

## 8. Primary Sources & Citations

- [ZeroMQ `libzmq` Releases (`4.3.5` MPL-2.0 Relicensing & Draft APIs)](https://github.com/zeromq/libzmq/releases)
- [ZeroMQ RFC 37 — ZMTP/3.1 Wire Protocol Specification](https://rfc.zeromq.org/spec/37/)
- [ZeroMQ RFC 26 — CurveZMQ Authentication & Encryption Protocol](https://rfc.zeromq.org/spec/26/)
- [CVE-2019-13132 — `libzmq` CURVE `INITIATE` Stack Overflow](https://www.cve.org/CVERecord?id=CVE-2019-13132) & [Exploit Chain Analysis](https://github.com/dinosn/cve-2019-13132-lab)
- [NNG (`nanomsg/nng`) Releases (`v1.12.1`, `2.0.0-rc2`, DTLS 1.3, Security Fixes)](https://github.com/nanomsg/nng/releases)
- [NNG 2.0.0 Alpha 2 Discussion (Socket Activation & Lock Reduction)](https://github.com/nanomsg/nng/discussions/2050)
- [`anng` — Safe Async Rust Bindings for NNG (`docs.rs`)](https://docs.rs/crate/anng/latest)
- [EMQX 2026 Open-Source MQTT Brokers Comparison (NanoMQ on NNG)](https://www.emqx.com/en/blog/a-comprehensive-comparison-of-open-source-mqtt-brokers-in-2023)
- [Benchmarking Message Brokers for IoT Edge Computing (arXiv:2603.21600v1, Mar 2026)](https://arxiv.org/html/2603.21600v1)
- [Comparing the Performance of Zenoh, MQTT, Kafka, and DDS](https://zenoh.io/blog/2023-03-21-zenoh-vs-mqtt-kafka-dds/)
