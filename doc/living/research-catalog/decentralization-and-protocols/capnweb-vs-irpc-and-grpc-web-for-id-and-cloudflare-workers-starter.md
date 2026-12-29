# Cap'n Web vs. `irpc 1.0` and gRPC-Web for Browser, Rust P2P & Cloudflare Workers

- **Slug**: `capnweb-vs-irpc-and-grpc-web-for-id-and-cloudflare-workers-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Cap'n Web Promise-Pipelining Object-Capability RPC](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [Cap'n Web Workers RPC Interop, Session Recovery & Stub Ownership (2026)](./capnweb-workers-rpc-interop-session-recovery-and-stub-ownership-2026.md)
  - [Iroh 1.0 & `iroh-blobs` `irpc` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [UCAN 1.0 Delegation vs Meadowcap & NATS JWT](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)

## 1. Executive Summary & Architectural Split

Comparing **Cap'n Web** (`cloudflare/capnweb`), **`irpc 1.0`** (`n0-computer/irpc`, released November 10, 2026), and **gRPC-Web / Connect on Cloudflare Workers** (updated December 23, 2026) reveals that these three RPC systems optimize for fundamentally different network boundaries rather than competing head-to-head:

1. **Cap'n Web** excels at **1-RTT browser-to-edge promise pipelining** and session-scoped bidirectional object capabilities over HTTP batch, WebSocket, and `postMessage()`—but as of late December 2026, **WebSocket sessions cannot hibernate Durable Objects** (`capnweb#36`, `workerd#6087`), and stream forwarding (`#295`–`#311`) plus `capnweb-validate` overhead (`#320`) remain open blockers ([capnweb#36](https://github.com/cloudflare/capnweb/issues/36), [workerd#6087](https://github.com/cloudflare/workerd/issues/6087), [capnweb Issues](https://github.com/cloudflare/capnweb/issues)).
2. **`irpc 1.0`** provides a **stable, zero-overhead Rust in-process and QUIC cross-process RPC layer** (varint length-prefixed `postcard` over `iroh` / `noq` bidirectional QUIC streams) with cancellation-safe streaming sends, structured error separation, and schema-hash protocol evolution (`irpc-schema`)—ideal for Rust-to-Rust P2P and embedded/cluster services, but not a native browser-to-HTTP-Worker wire protocol ([irpc 1.0 Release](https://www.iroh.computer/blog/irpc-1-0)).
3. **gRPC-Web / Connect on Cloudflare Workers** now supports **native gRPC ↔ gRPC-Web edge translation** (`fetch()`, `cf.grpcWeb: "convert"`), giving full-duplex bidirectional streaming between native gRPC clients/servers and Workers—yet **browser gRPC-Web clients (`createGrpcWebTransport()`) remain limited to unary and server-streaming calls** (no client or bidi streaming), and Cloudflare Access does not protect proxied gRPC traffic ([Cloudflare Workers gRPC Docs](https://developers.cloudflare.com/workers/runtime-apis/grpc/)).

## 2. Protocol & Capability Comparison Matrix

| Dimension                        | Cap'n Web (`cloudflare/capnweb`)                                                     | `irpc 1.0` (`n0-computer/irpc`)                                                      | gRPC-Web / Connect on Workers                                                               |
| :------------------------------- | :----------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| **Wire Format**                  | JSON with array-escaped capability stubs & types                                     | Varint length-prefixed `postcard` + 1-byte commit/cancel marker for `mpsc`           | Protobuf (binary or JSON) with length-prefixed frames; trailers in body                     |
| **Transports**                   | HTTP batch, WebSocket, `postMessage()`                                               | In-process `tokio` channels (zero-copy) or QUIC bidi streams (`iroh`/`noq`)          | HTTP/1.1–HTTP/2 (`fetch()`); Cloudflare translates native gRPC ↔ gRPC-Web                   |
| **Promise Pipelining (1-RTT)**   | **Yes** (chained calls resolve in 1 RTT)                                             | No (independent QUIC streams per request; 0-RTT/1-RTT QUIC setup)                    | No (waterfall RTTs for dependent calls)                                                     |
| **Streaming (Browser)**          | WebSocket bidirectional; `ReadableStream`/`WritableStream` bugs open (`#295`–`#311`) | N/A natively in browser without WebTransport/Wasm QUIC bridge                        | **Unary & server streaming only** in `createGrpcWebTransport()`; direct HTTP is half-duplex |
| **Streaming (Native / Server)**  | WebSocket / Workers RPC                                                              | **Full** (`notify`, `rpc`, `client_streaming`, `server_streaming`, `bidi_streaming`) | **Full duplex** for native gRPC ↔ Worker and Worker ↔ native gRPC                           |
| **DO Hibernation Compatibility** | **Blocked for WebSocket / DO-minted `RpcTarget`s** (`#36`, `workerd#6087`)           | N/A (runs on Rust/QUIC nodes, not DO isolates)                                       | Stateless per-request `fetch()`; compatible with DO hibernation via stateless edge          |
| **Protocol Evolution**           | Duck-typed JS/TS methods; optional `capnweb-validate`                                | `Handler::skip_bad_requests` + `irpc-schema` (BLAKE3 hash per RPC call)              | Protobuf field numbers & wire compatibility                                                 |
| **Observability**                | Custom spans requested (`#269`)                                                      | Built-in `tracing` spans keyed by QUIC stream ID nested in connection span           | Standard HTTP/Connect interceptors & OTel                                                   |

## 3. Deep-Dive Findings on Active 2026 Blockers

### 3.1 Cap'n Web Durable Object Hibernation & Cost Trap (`#36`, `workerd#6087`)

- **Mechanism**: Cap'n Web registers active event listeners directly on the WebSocket (`src/websocket.ts`), and the Workers runtime (`workerd`) cannot serialize or rebind in-isolate `RpcTarget` instances across Durable Object eviction and reconstruction ([workerd#6087](https://github.com/cloudflare/workerd/issues/6087)).
- **Subtlety Confirmed by Kenton Varda (`#36`)**: Returning a **root Durable Object stub** from a stateless routing Worker over Cap'n Web does _not_ by itself block hibernation—only active in-flight calls or client-held stubs pointing at functions/`RpcTarget` objects inside the DO's isolate pin the DO awake ([capnweb#36](https://github.com/cloudflare/capnweb/issues/36)).
- **Concrete Cost Impact**: An operator (`tim-hub`, August 10, 2026) reported that in a DO-per-user architecture where a stateless Worker holds an RPC stub returned from a DO, an idle browser tab keeps the DO execution context open indefinitely, billing **460.8 GB-s per hour** per idle tab ([workerd#6087](https://github.com/cloudflare/workerd/issues/6087)). Cloudflare's own Agents SDK explicitly warns that `?__agents_transport=capnweb` pins the Durable Object in memory and does not hibernate, unlike `cf-websocket` ([Cloudflare Agents Lifecycle Docs](https://github.com/cloudflare/agents/blob/main/docs/agents/lifecycle.md)).
- **Mitigation Today**: Use Cap'n Web over **HTTP batch** (stateless 1-RTT pipelining) for short-lived browser → Worker → DO calls, or terminate idle browser WebSockets with `ctx.acceptWebSocket()` (`cf-websocket`) until `workerd#6087` lands hibernatable `RpcTarget`s.

### 3.2 `irpc 1.0` Wire Stability, Cancellation Safety & Protocol Evolution

Released November 10, 2026, `irpc 1.0` stabilized three production-critical semantics ([irpc 1.0 Release](https://www.iroh.computer/blog/irpc-1-0)):

1. **Cancellation-Safe Remote `mpsc` Sends**: Because varint length-prefixed framing commits the sender to `length` bytes once the prefix is written, `irpc 1.0` appends a committed/cancelled marker byte so a dropped/timed-out send future does not corrupt or terminate the surrounding `mpsc` stream.
2. **Structured Error Separation**: Splits local `SendError::ReceiverClosed` from remote `RpcSendError` (`MaxSizeExceeded`, `EncodeFailed`, `Closed`, `Remote { code }`, `ConnectionClosed`, `ConnectionFailed`) for deterministic retry and logging policies.
3. **Zero-Downtime Evolution (`skip_bad_requests` & `irpc-schema`)**: Enabling `Handler::skip_bad_requests` from day one lets older servers return `ErrorCode::RequestDecodeFailed` on unknown enum variants without tearing down the QUIC connection; `irpc-schema` layers BLAKE3 structural/semantic call hashes on top to multiplex evolving protocols over a single ALPN.

### 3.3 Cloudflare Workers gRPC-Web Constraints (Dec 2026)

Cloudflare's December 23, 2026 Workers gRPC documentation establishes three hard operational boundaries ([Cloudflare Workers gRPC Docs](https://developers.cloudflare.com/workers/runtime-apis/grpc/)):

1. **No Browser Client/Bidi Streaming**: `@connectrpc/connect-web`'s `createGrpcWebTransport()` cannot stream request bodies; only unary and server streaming work from browsers.
2. **Trailer Fragility**: Handlers must return the streaming `Response` directly—buffering with `arrayBuffer()` and setting a fixed `Content-Length` causes native gRPC clients to fail with `invalid envelope flags 128`. Message compression must also be disabled on native clients calling Workers so trailer frames remain uncompressed for HTTP/2 trailer conversion.
3. **Security Boundary**: **Cloudflare Access does not protect proxied gRPC traffic**; Workers must authenticate every gRPC call explicitly in application code.

## 4. Failure Modes & Trade-Offs Summary

- **Cap'n Web Stream & Validation Traps**: Open issues `#311`/`#303` (`ReadableStream` fails on settled results or `map()`), `#297` (`WritableStream` fails through forwarded stubs), `#295` (locked `ReadableStream` hangs receiver), `#153` (client WS memory leak), `#141` (duplicate export IDs), and `#320` (`capnweb-validate` taking seconds on large stub-free payloads) rule out Cap'n Web for bulk binary streaming or heavy schema-validated payloads ([capnweb Issues](https://github.com/cloudflare/capnweb/issues)).
- **`irpc 1.0` Browser Friction**: `irpc` relies on QUIC bidirectional streams (`iroh`/`noq`) and Rust `postcard` types—running it directly in browsers requires a Wasm + WebTransport/relay bridge rather than native `fetch()`/`WebSocket`.
- **gRPC-Web Waterfall Latency**: Lacks promise pipelining; multi-step browser workflows incur sequential RTTs unless manually aggregated into bespoke BFF endpoints.

## 5. Cross-Platform, Wasm & Android Implications

- **Browsers & Cloudflare Workers**: Use **Cap'n Web HTTP batch** for 1-RTT multi-step browser API workflows, **`cf-websocket` (`ctx.acceptWebSocket()`)** for idle-heavy Durable Object push/presence channels, and **Connect / gRPC-Web** only when interoperating with existing Protobuf/gRPC services (avoiding Cloudflare Access reliance).
- **Rust Native, Linux/Talos & Android**: Use **`irpc 1.0`** over Iroh QUIC connections for all native peer-to-peer, mobile (UniFFI/Rust), and cluster RPC—giving zero-overhead in-process testing, ESP32-grade footprint, and built-in `tracing` correlation.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `irpc 1.0` release date (Nov 10, 2026), wire format (varint length-prefixed `postcard` + cancellation marker byte), `SendError`/`RpcSendError`, `Handler::skip_bad_requests`, `irpc-schema` BLAKE3 hashing, and QUIC stream ID `tracing` spans are verified from [irpc 1.0 Release](https://www.iroh.computer/blog/irpc-1-0).
  - Cap'n Web hibernation blockers (`capnweb#36`, `workerd#6087`), Kenton Varda's root-DO-stub vs. isolate-`RpcTarget` distinction, the `460.8 GB-s/hour` idle-tab billing calculation, and open issues (`#153`, `#295`, `#297`, `#303`, `#311`, `#320`) are verified from GitHub issues and [Cloudflare Agents Lifecycle Docs](https://github.com/cloudflare/agents/blob/main/docs/agents/lifecycle.md).
  - Workers gRPC ↔ gRPC-Web conversion matrix, half-duplex direct HTTP limit, browser `createGrpcWebTransport()` unary/server-stream limit, `invalid envelope flags 128` buffering pitfall, and Cloudflare Access non-coverage are verified from [Cloudflare Workers gRPC Docs](https://developers.cloudflare.com/workers/runtime-apis/grpc/).
- **Vendor Claims**:
  - `irpc`'s suitability for ESP32 IoT devices and zero-overhead in-process channel performance are n0.computer engineering claims in the `irpc 1.0` announcement.
  - Cloudflare's planned timeline for hibernatable `RpcTarget` support ("perhaps next quarter", commented Feb 25, 2026 in `workerd#6087`) is an unshipped roadmap statement.
- **Speculation / Open Unknowns**:
  - Concrete end-to-end latency and payload-size benchmarks comparing Cap'n Web HTTP batch vs. Connect/gRPC-Web on `Launchpad` browser flows remain to be measured in a live Worker benchmark.

## Supplemental: Relevance to `developing-today/code`

- **`id` (Hybrid Edge + P2P Split)**: Keep all peer-to-peer, local-first, and Android/Rust-to-Rust RPC on **`irpc 1.0`** over Iroh QUIC (turning on `Handler::skip_bad_requests` from day one for forward-compatible `id-graph-v1` / `id-wants-protocol` evolution). Do **not** force `irpc` into browser `fetch()` or force Cap'n Web into Rust-to-Rust P2P.
- **`Launchpad` & `Super`**: Use **Cap'n Web over HTTP batch** at the browser-to-Cloudflare-Worker boundary for 1-RTT pipelined API calls without GraphQL boilerplate, while keeping long-lived idle Durable Object connections on **`ctx.acceptWebSocket()` (`cf-websocket`)** to avoid the `460.8 GB-s/hour` isolate-pinning bill until `workerd#6087` ships. Keep bulk binary/asset streaming on R2 / HTTP range or `iroh-blobs` (never Cap'n Web `ReadableStream`).
- **`Fleet` & `Roc`**: Use `irpc 1.0` for `Fleet` node-to-node Rust services and `iroh-blobs` artifact transfer; use Cloudflare Workers native gRPC conversion only when bridging external third-party gRPC ecosystems (with explicit Worker-level auth, never relying on Cloudflare Access). `Roc` arcade web shells can use Cap'n Web HTTP batch for lightweight lobby/leaderboard RPC while keeping live match frames on WebRTC/Matchbox.

## 7. Primary Sources

1. [irpc 1.0 — Stable RPC for the iroh ecosystem (n0.computer, Nov 10, 2026)](https://www.iroh.computer/blog/irpc-1-0)
2. [gRPC · Cloudflare Workers Docs (Updated Dec 23, 2026)](https://developers.cloudflare.com/workers/runtime-apis/grpc/)
3. [Support for Hibernatable RPC Targets in Workers Runtime — cloudflare/workerd#6087](https://github.com/cloudflare/workerd/issues/6087)
4. [WebSocket Hibernation — cloudflare/capnweb#36](https://github.com/cloudflare/capnweb/issues/36)
5. [Open Issues — cloudflare/capnweb](https://github.com/cloudflare/capnweb/issues)
6. [Cloudflare Agents Lifecycle Docs (cf-websocket vs. Cap'n Web)](https://github.com/cloudflare/agents/blob/main/docs/agents/lifecycle.md)
