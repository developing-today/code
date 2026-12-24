# `capnp-rust 0.25.6` & Cap'n Web vs. gRPC and Iroh RPC for `id`, `fleet` & Cloudflare

- **Slug**: `capnp-rust-0256-capnweb-vs-grpc-iroh-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Cap'n Proto (`1.x`–`1.4.0`) & `capnp-rust` (`0.25.6`) Deep Dive](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
  - [Cap'n Web (Cloudflare, 2025–2026)](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)

## Protocol Selection Sketch

| Dimension                   | `capnp-rust 0.25.6`                            | Cap'n Web (Cloudflare)           | gRPC / Tonic (Protobuf)              | Iroh QUIC Streams                    |
| :-------------------------- | :--------------------------------------------- | :------------------------------- | :----------------------------------- | :----------------------------------- |
| **Promise Pipelining**      | Native (1 RTT chained calls)                   | Native (JS/HTTP/WS ocap)         | No (1 RTT per dependent call)        | App-layer choice                     |
| **Zero-Copy Decode**        | Yes (strict traversal limits required)         | No (JSON/JS objects)             | No (allocating parse)                | Depends on framing                   |
| **Tokio `Send` Ergonomics** | `!Send` (`LocalSet` reactor)                   | Browser/Workers single-threaded  | Multi-threaded `Send` native         | Multi-threaded `Send` native         |
| **Best Fit in Our Stack**   | High-RTT ocap RPC & IPC across `fleet`/homelab | Browser ↔ Cloudflare Workers RPC | Standard K8s/AuthZ (SpiceDB/OpenFGA) | NAT-traversed P2P transport for `id` |
