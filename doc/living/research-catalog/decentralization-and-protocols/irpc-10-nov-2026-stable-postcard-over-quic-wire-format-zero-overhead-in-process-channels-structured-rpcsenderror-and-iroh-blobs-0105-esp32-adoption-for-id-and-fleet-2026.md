# `irpc 1.0` (Nov 2026): Stable Length-Prefixed `postcard`-over-QUIC Wire Format, Zero-Overhead In-Process Channels, Structured `RpcSendError` & Ecosystem Adoption (`iroh-blobs 0.105`, `iroh-smol-kv`, ESP32) for `id` and `fleet`

- **Catalog lane**: Decentralization & Protocols (Lane 2)
- **Batch**: `research-library-lane2-b207-v1`
- **Status**: `r2` deep-dive reference (verified against `iroh.computer/blog/irpc-1-0` Nov 2026, `n0-computer/iroh-blobs` `0.104`/`0.105`, `iroh-share`, `iroh-smol-kv`, and `@rklaehn.bsky.social` ESP32-S3 notes as of December 2026)
- **Scope**: **`irpc 1.0` (Nov 2026)** — n0's stable Rust RPC crate for **`iroh 1.x`** and **`noq` QUIC** — covering its enum-driven `#[rpc_requests]` macro, zero-allocation in-process `tokio` channel fast path, stable length-prefixed `postcard` wire format, cancellation-safe streaming sends, structured local-vs-serialization-vs-transport `RpcSendError` taxonomy, and immediate adoption across `iroh-blobs 0.104`/`0.105`, `iroh-share`, `iroh-smol-kv`, and ESP32-S3 — contrasted against [Rust Protobuf 2026 (`tonic 0.14.11` + `tonic-prost`)](./rust-protobuf-2026-google-protobuf-supersession-tonic-01411-tonic-prost-split-and-gin-tonic-vs-prost-0143-capnproto-postcard-for-id-fleet-and-launchpad-2026.md), [ConnectRPC-Rust `0.1.0`](./connectrpc-rust-010-connect-es-websocket-streaming-tonic-01411-and-cloudflare-workers-native-grpc-dec-2026-vs-capnweb-and-irpc-for-id-fleet-and-launchpad-2026.md), and [Cap'n Proto `1.4` & `capnp-rust 0.25.6`](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md) for **`id`** and **`fleet`**.

---

## 1. Executive Summary & Architectural Verdict

In **November 2026**, number 0 (`n0-computer`) released **`irpc 1.0`**—the stable RPC layer underpinning `iroh-blobs` (`0.104`/`0.105`), `iroh-gossip` (road to `1.0`), `iroh-share`, and `iroh-smol-kv` ([`iroh.computer/blog/irpc-1-0`](https://www.iroh.computer/blog/irpc-1-0); [`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md); [`iroh-smol-kv` Lib.rs](https://lib.rs/crates/iroh-smol-kv)). Unlike gRPC/Tonic or Cap'n Proto, `irpc 1.0` is purpose-built for Rust-to-Rust async services running over **QUIC (`iroh` or `noq`)** _and_ **in-process `tokio` channels** with identical APIs:

1. **Zero-Overhead In-Process Fast Path**: Local calls skip serialization entirely and pass Rust structs directly over `tokio::sync::oneshot` / `mpsc` channels with zero extra heap allocations—enabling `select!` and standard Rust stream combinators.
2. **Minimal Stable Wire Format**: Cross-process calls serialize messages as **length-prefixed `postcard`** payloads directly over cheap QUIC streams (delegating encryption, multiplexing, flow control, and termination signalling to QUIC/`noq`/`iroh`).
3. **Production Error & Cancellation Semantics (`1.0` Milestone)**: `1.0` stabilized cancellation-safe streaming sends, protocol evolution, and a clean error hierarchy separating local (`SendError::ReceiverClosed`) from remote serialization/transport failures (`RpcSendError::MaxSizeExceeded`, `EncodeFailed { source: postcard::Error }`, `Closed`, `Remote { code: ErrorCode }`, `ConnectionClosed`).
4. **Embedded & Homelab Reach**: Lightweight enough for **ESP32-S3** IoT nodes (matching Drew's homelab ESP32 control hardware!) where `iroh 1.0` already compiles and runs out of the box ([`@rklaehn.bsky.social`](https://bsky.app/profile/rklaehn.bsky.social)).

For **`id`** and **`fleet`**:

- **Standardize internal Rust-to-Rust `id` & `fleet` P2P RPCs on `irpc 1.0`**: Eliminates `protoc`/`.proto` build complexity, unifies in-process actor boundaries with remote `iroh 1.7.0` QUIC peers, and inherits `iroh-blobs 0.105` / `iroh-gossip` compatibility automatically.
- **Keep `tonic 0.14.11` / ConnectRPC strictly at polyglot HTTP/gRPC edges** (browsers, OTLP, Talos/Kubernetes APIs) and **Cap'n Proto / `capnweb`** where cross-language capability promise pipelining is required.

---

## 2. Protocol Patterns & Error Taxonomy (`irpc 1.0`)

- **Six Interaction Patterns (`#[rpc_requests]` enum macro)**:
  - `notify` (`tx: none`, `rx: none`) & `notify_streaming` (`tx: none`, `rx: mpsc`)
  - `rpc` (`tx: oneshot`, `rx: none`) & `client_streaming` (`tx: oneshot`, `rx: mpsc`)
  - `server_streaming` (`tx: mpsc`, `rx: none`) & `bidi_streaming` (`tx: mpsc`, `rx: mpsc`)
- **Actionable Error Recovery (`SendError` / `RpcSendError`)**:
  - `SendError::ReceiverClosed` → local task dropped receiver (do not blame network).
  - `RpcSendError::MaxSizeExceeded` / `EncodeFailed` → payload/schema bug (never blindly retry).
  - `RpcSendError::Remote { code }` / `ConnectionClosed` → peer stream reset or QUIC disconnect (eligible for idempotent retry/reconnect).

---

## 3. Comparison Matrix: RPC Frameworks for `id`, `fleet` & `Launchpad` (Dec 2026)

| Framework                             | Wire Format & Transport                               | In-Process Zero-Copy Path                   | Polyglot / Browser Support           | Status (Dec 2026)         | Best Fit                                              |
| :------------------------------------ | :---------------------------------------------------- | :------------------------------------------ | :----------------------------------- | :------------------------ | :---------------------------------------------------- |
| **`irpc 1.0`**                        | Length-prefixed `postcard` over QUIC (`iroh` / `noq`) | **Yes** (`tokio` `oneshot`/`mpsc`, 0 alloc) | Rust-native (Wasm via Iroh browser)  | **1.0 Stable** (Nov 2026) | **Default** for `id`/`fleet` P2P & embedded ESP32 RPC |
| **`tonic 0.14.11` + `tonic-prost`**   | Protobuf over HTTP/2                                  | No (loopback serialization)                 | **Universal** (Go, TS, Java, Python) | Stable (`grpc/grpc-rust`) | External gRPC, OTLP & Talos/K8s APIs                  |
| **ConnectRPC-Rust `0.1.0`**           | Protobuf/JSON over HTTP/1.1–3                         | No                                          | **Excellent** (browser-native)       | Early (`0.1.0`)           | Browser-to-`Launchpad` / Cloudflare Workers RPC       |
| **Cap'n Proto (`capnp-rust 0.25.6`)** | Zero-copy Cap'n Proto + OCap                          | Partial                                     | Multi-language + `capnweb`           | Production                | Cross-language capability & promise-pipelined RPC     |

---

## 4. Sources & References

1. [Iroh Blog — `irpc 1.0`: Stable RPC for the Iroh Ecosystem (Nov 2026)](https://www.iroh.computer/blog/irpc-1-0) — Verified `#[rpc_requests]` 6-pattern matrix, zero-overhead in-process `tokio` channels, length-prefixed `postcard` wire format, and `SendError`/`RpcSendError` hierarchy.
2. [GitHub — `n0-computer/iroh-blobs` `CHANGELOG.md` (Nov 2026)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md) — Verified `iroh-blobs` `0.104+` migration to `irpc 1.0` (`#335`).
3. [GitHub — `n0-computer/iroh-share` Releases](https://github.com/n0-computer/iroh-share/releases) — Verified `irpc 1.0` + `iroh-blobs 0.105` upgrade.
4. [Lib.rs — `iroh-smol-kv` (Nov 19, 2026)](https://lib.rs/crates/iroh-smol-kv) — Verified `irpc 1.0+derive+rpc+stream` ecosystem adoption.
5. [Bluesky — `@rklaehn.bsky.social`](https://bsky.app/profile/rklaehn.bsky.social) — Verified `irpc 1.0` release and `iroh 1.0` running on Xtensa ESP32-S3.

### Related Sibling Catalog References

- [Iroh `1.0` & `iroh-blobs` `0.90`–`1.0`: Connection Pool, Provider Events & Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [Rust Protocol Buffers in 2026 (`google-protobuf`, `tonic 0.14.11` + `tonic-prost` & `gin-tonic`)](./rust-protobuf-2026-google-protobuf-supersession-tonic-01411-tonic-prost-split-and-gin-tonic-vs-prost-0143-capnproto-postcard-for-id-fleet-and-launchpad-2026.md)
- [ConnectRPC-Rust `0.1.0`, `tonic 0.14.11` & Cloudflare Workers Native gRPC (Dec 2026)](./connectrpc-rust-010-connect-es-websocket-streaming-tonic-01411-and-cloudflare-workers-native-grpc-dec-2026-vs-capnweb-and-irpc-for-id-fleet-and-launchpad-2026.md)
- [Cap'n Proto `1.4` & `capnp-rust 0.25.6`: Zero-Copy OCap RPC & Promise Pipelining](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
