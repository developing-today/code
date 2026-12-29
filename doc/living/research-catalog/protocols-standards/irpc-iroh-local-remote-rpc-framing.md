# `irpc` (`1.0`) — Unified In-Process & Remote QUIC RPC Framing in Iroh (`0.90`–`1.0`)

- **Slug**: `irpc-iroh-local-remote-rpc-framing`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (deep dive)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [`iroh-blobs` v0.90–v0.105 & 16 KiB Bao Chunk Groups](../software-tools/iroh-blobs-0105-irpc-bao-chunk-groups.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)
  - [`id-wants-protocol`](./id-wants-protocol.md)

## 1. Executive Summary

**`irpc`** (`n0-computer/irpc`, stabilized at **`1.0`** on **November 10, 2026**) is a minimal, Tokio-native Rust RPC crate designed for Iroh protocols that unifies **zero-serialization in-process actor channels** and **remote QUIC RPC** (`iroh` endpoint-ID dialing or `noq` socket-address dialing) behind a single strongly typed `Client` and `#[rpc_requests]` enum ([Iroh Blog — `irpc 1.0`, Nov 10, 2026](https://www.iroh.computer/blog/irpc-1-0), [docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).

Evolved out of `quic-rpc` and deployed across `iroh-blobs` (`v0.90`–`v0.105`), `irpc` intentionally avoids transport-agnostic over-abstraction, cross-language IDL generators, and automatic schema versioning. In exchange, it delivers **zero-overhead in-process `tokio::sync::oneshot`/`mpsc` message passing**, **varint length-prefixed `postcard` framing** over cheap QUIC bidirectional streams, compile-time enforcement of per-method channel patterns, and a footprint small enough for **ESP32 IoT prototypes**—making it an ideal Rust-to-Rust service boundary for `id`, `Fleet`, and `Super` daemons.

## 2. Architecture, Wire Framing & Interaction Patterns

### 2.1 Dual-Path Execution Model (Local vs. Remote)

- **In-Process Path (`local`)**: Uses `tokio::sync::oneshot` and `tokio::sync::mpsc` directly. Messages are **never serialized**, and senders/receivers special-case in-process paths to avoid heap allocations. Disabling the `rpc` Cargo feature strips all QUIC/network dependencies—leaving only `serde`, `tokio`, and `tokio-util`—and turns `RequestError` into an empty enum because local dispatch cannot fail over a network ([docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).
- **Remote Path (`iroh` & `noq` QUIC)**: Opens a QUIC stream per RPC invocation directly on `noq` streams (either via `noq` socket-address dialing for localhost/LAN or `iroh` endpoint-ID dialing for P2P/NAT traversal). Because `irpc` does **not** hide `noq`'s `SendStream`/`RecvStream`, callers can tune per-request **QUIC stream priority** or use advanced features like **out-of-order receiving** ([docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).
- **Wire Format**: Every remote message—even `oneshot` responses—is serialized with **`postcard`** and prefixed with a **`postcard` varint length**. Encryption, stream multiplexing, flow control/backpressure, and termination signaling are delegated entirely to QUIC ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0)).

### 2.2 Compile-Time Channel & Pattern Matrix

Protocol authors define one `#[derive(Serialize, Deserialize)]` request enum annotated with `#[rpc_requests(message = ...)]`, attaching typed `tx` (response) and `rx` (client-update) channels per variant. `irpc::Client` exposes only the methods valid for each variant's channel signature at compile time ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0), [Iroh Blog — IRPC](https://www.iroh.computer/blog/irpc)):

| `tx` (Server → Client) | `rx` (Client → Server) = `none`              | `rx` = `mpsc`                               |
| :--------------------- | :------------------------------------------- | :------------------------------------------ |
| **`none`**             | `notify` (fire-and-forget)                   | `notify_streaming` (client push stream)     |
| **`oneshot`**          | `rpc` (1 request → 1 response)               | `client_streaming` (N updates → 1 response) |
| **`mpsc`**             | `server_streaming` (1 request → N responses) | `bidi_streaming` (N updates ↔ N responses)  |

### 2.3 `1.0` Error Taxonomy & Cancellation Semantics

Most of the stabilization work for `irpc 1.0` focused on **errors and cancellation** ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0)):

- **Structured `SendError` Split**: Clearly separates local closure (`SendError::ReceiverClosed`) from remote failures (`SendError::Rpc { source: RpcSendError }`), with `RpcSendError` distinguishing serialization/bounds errors (`MaxSizeExceeded`, `EncodeFailed`, `Closed`) from transport/peer failures (`Remote { code: ErrorCode }`, `ConnectionClosed`).
- **Proactive Peer-Close Detection**: `Sender::closed()` lets writers detect remote cancellation without waiting for the next send, wrapping `tokio::sync::mpsc::Sender::closed` locally and QUIC `SendStream::stopped` remotely ([Iroh Blog — IRPC](https://www.iroh.computer/blog/irpc)).
- **Observability**: Optional `tracing-subscriber-03` feature (paired with `irpc-opentelemetry`) propagates distributed trace span context across remote RPC boundaries ([docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).

## 3. Comparative Trade-Offs: `irpc 1.0` vs. `tonic` (gRPC), `tarpc` & Cap'n Proto

| Dimension                    | `irpc` (`1.0`)                                                                     | `tonic` (gRPC / HTTP/2)                               | `tarpc`                                               | Cap'n Proto RPC                                       |
| :--------------------------- | :--------------------------------------------------------------------------------- | :---------------------------------------------------- | :---------------------------------------------------- | :---------------------------------------------------- |
| **In-Process Overhead**      | Zero-serialization `tokio` channels (no framing/alloc)                             | Loopback TCP/UDS + Protobuf encode/decode             | In-memory channel transport still serializes or boxes | Local capability calls still traverse schema builders |
| **Transport & Multiplexing** | QUIC (`iroh` endpoint ID or `noq` socket); no head-of-line blocking across streams | HTTP/2 over TCP/TLS (TCP HoL blocking across streams) | Pluggable (`tokio-serde` over TCP/UDS)                | Byte streams (TCP/UDS) with promise pipelining        |
| **Wire Format & Size**       | `postcard` + varint length prefix (compact, ESP32-friendly)                        | Protobuf + HTTP/2 headers                             | `serde` (bincode/JSON/cbor)                           | Zero-copy canonical wire structs                      |
| **Cross-Language Interop**   | **Non-goal** (Rust-to-Rust; third-party `tmc/go-iroh` implements Go wire helpers)  | First-class polyglot (`.proto` IDL)                   | Rust-to-Rust                                          | First-class polyglot (`.capnp` IDL)                   |
| **Schema Versioning**        | **Manual** (enum tags / protocol ALPNs managed by app)                             | Built-in Protobuf field numbering & backward compat   | Manual (`serde`)                                      | Built-in struct evolution rules                       |
| **Streaming & Backpressure** | Native QUIC per-stream flow control + `Stream`/`Sink` adapters                     | HTTP/2 stream flow control                            | Unary-focused (streaming requires manual layering)    | Explicit flow control + promise pipelining            |

## 4. Failure Modes & Design Guardrails

- **Non-Serializable Rust Error Types**: All request, update, and response payloads must implement `Serialize`/`Deserialize` even when the `rpc` feature is disabled. Standard `anyhow::Error` or `std::io::Error` cannot cross `irpc` boundaries directly—services must define compact serializable domain error enums ([Iroh Blog — IRPC](https://www.iroh.computer/blog/irpc)).
- **No Built-In Wire Versioning**: Because `postcard` encodes enum discriminants and struct fields positionally without field tags, reordering or inserting enum variants silently breaks rolling upgrades between mismatched `Fleet` or `id` nodes. **Mitigation**: Version protocols explicitly via QUIC ALPN identifiers (e.g., `/developing-today/fleet-rpc/v1`) and append-only enum discipline.
- **Unbounded Message Payloads**: Without enforcing `MaxSizeExceeded` bounds on incoming frames, a misbehaving peer can trigger memory spikes during `postcard` deserialization; keep large binary payloads out-of-band in `iroh-blobs` (16 KiB Bao verified streaming) and pass BLAKE3 hashes over `irpc`.
- **Tokio Runtime Lock-In**: `irpc` explicitly targets Tokio and is not runtime-agnostic (`smol`/`async-std` are unsupported).

## 5. Cross-Platform, Wasm & Android Implications

- **Linux / macOS / Windows / Android**: Compiles cleanly as pure Rust over `tokio` + `noq`/`iroh` across desktop and `aarch64-linux-android` targets.
- **Embedded / IoT**: `n0-computer` reports running `irpc` in ESP32 proofs of concept thanks to `postcard`'s minimal footprint and feature-gated `rpc` dependencies ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0)).
- **WebAssembly (`wasm32`)**: Raw `noq` UDP/QUIC sockets are unavailable in browsers; browser clients (`id-web`) must either use in-process `irpc` (with `rpc` disabled) or terminate remote calls through a WebTransport/WebSocket gateway.

## 6. Evidence Classification

### Verified Facts

- `irpc 1.0` shipped November 10, 2026 as the stable RPC layer for Iroh, evolving from `quic-rpc` ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0), [docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).
- `irpc` explicitly lists cross-language interop, built-in versioning, pretending remote calls are local sync fns, and runtime-agnosticism as **non-goals**; it is Tokio-only and binds exclusively to `noq` and `iroh` QUIC streams ([docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).
- Remote wire framing uses `postcard` serialization with `postcard` varint length prefixes (including for `oneshot` channels), while in-process calls use zero-serialization `tokio::sync::oneshot`/`mpsc` channels; disabling the `rpc` feature leaves only `serde`, `tokio`, and `tokio-util` ([docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).
- `irpc 1.0` separates `SendError::ReceiverClosed` (local) from `SendError::Rpc { source: RpcSendError }` (`MaxSizeExceeded`, `EncodeFailed`, `Closed`, `Remote { code }`, `ConnectionClosed`) and supports OpenTelemetry span propagation via `tracing-subscriber-03` / `irpc-opentelemetry` ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0), [docs.rs/irpc](https://docs.rs/irpc/latest/irpc/)).

### Vendor / Community Claims

- `n0-computer` reports using `irpc` across all internal and public Iroh protocols as well as ESP32 IoT proofs of concept ([Iroh Blog — `irpc 1.0`](https://www.iroh.computer/blog/irpc-1-0)).
- Independent third-party package `github.com/tmc/go-iroh` (Dec 19, 2026) documents clean-room Go `irpc` postcard-framed RPC helpers targeting wire compatibility with Rust `iroh` ([pkg.go.dev/github.com/tmc/go-iroh](https://pkg.go.dev/github.com/tmc/go-iroh)).

### Speculation & Open Prototype Questions

- End-to-end throughput and tail-latency benchmarks comparing `irpc 1.0` (over `noq` localhost QUIC) vs. `tonic` over Unix domain sockets for `Fleet` daemon control planes have not yet been run in `developing-today/code`.

## 7. Relevance to `developing-today/code`

- **`id`**: Unifies `id`'s local in-process store/service actors and remote Iroh peer RPCs (e.g., `id-wants-protocol` and `iroh-blobs` sub-APIs) under one Rust trait/enum surface with zero local serialization tax.
- **Fleet**: Ideal control-plane RPC layer for Rust-to-Rust `Fleet` node daemons over `iroh` (NAT-traversed endpoint IDs) or `noq` (LAN sockets), paired with `irpc-opentelemetry` span propagation and ALPN-versioned protocols.
- **Super**: Lets `Super` run services embedded in-process during local development (zero serialization, single binary) and transparently split them across `noq`/Iroh processes in production without rewriting client call sites.
- **Launchpad & Roc**: Keep external/polyglot boundaries (e.g., Android Kotlin/JNI or Roc host FFI) on explicit C/HTTP/JSON/Protobuf contracts rather than `irpc`, using `irpc` strictly inside the Rust core.

## 8. Primary Citations

- [Iroh Blog — `irpc 1.0`: Stable RPC for the Iroh Ecosystem (Nov 10, 2026)](https://www.iroh.computer/blog/irpc-1-0)
- [`irpc` Rust API Documentation (`docs.rs/irpc`)](https://docs.rs/irpc/latest/irpc/)
- [Iroh Blog — IRPC Design Introduction (Jul 21, 2025)](https://www.iroh.computer/blog/irpc)
- [Iroh Blog — `iroh-blobs` v0.90 Upgrade Guide (Jul 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [`github.com/tmc/go-iroh` — Go Wire-Compatible `irpc` Helpers (Dec 19, 2026)](https://pkg.go.dev/github.com/tmc/go-iroh)
