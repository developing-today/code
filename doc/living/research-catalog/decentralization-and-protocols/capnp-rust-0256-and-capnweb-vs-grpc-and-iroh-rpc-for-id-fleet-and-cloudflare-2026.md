# `capnp-rust 0.25.6` & Cap'n Web vs. gRPC and Iroh RPC for `id`, `fleet` & Cloudflare

- **Slug**: `capnp-rust-0256-capnweb-vs-grpc-iroh-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Batch**: `lane2-b046` (`research-library-lane2-b046-v1`)
- **Status**: `r2` (promoted deep research; expanded from `r1` starter synthesis)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Cap'n Proto (`1.x`–`1.4.0`) & `capnp-rust` (`0.25.6`) Deep Dive](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
  - [Cap'n Web (Cloudflare, 2025–2026): Promise Pipelining & Object-Capability RPC](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [Iroh 1.0 & `iroh-blobs` `irpc` Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [UCAN 1.0 Delegation vs Meadowcap & NATS JWT for `id` and `fleet`](./ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet.md)

## 1. Executive Summary & Layered Protocol Recommendation

No single RPC layer cleanly spans all four boundaries of `developing-today/code` (browser UIs, Cloudflare Workers, homelab/`fleet` Rust services, and NAT-traversed P2P `id` devices). Instead, assign each protocol to the boundary where its wire model, concurrency semantics, and security guarantees excel:

1. **Browser ↔ Cloudflare Workers (`Launchpad` / `Super` interactive APIs)**: Use **Cap'n Web** (`cloudflare/capnweb`, `<10 kB` zero-dep TypeScript) for 1-RTT promise-pipelined HTTP batch and WebSocket capability RPC—keeping bulk binary transfers off Cap'n Web (on R2/HTTP or `iroh-blobs`) until its 2026 stream-forwarding issues mature ([Cloudflare Cap'n Web Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [cloudflare/capnweb GitHub](https://github.com/cloudflare/capnweb)).
2. **P2P NAT-Traversed Rust/Android Nodes (`id`)**: Use **Iroh QUIC + `irpc`** as the primary transport and modular RPC framing, avoiding `!Send` reactor friction while gaining QUIC hole-punching, connection migration, and native BLAKE3 blob transfer.
3. **High-RTT Rust ↔ Rust / Homelab ↔ `workerd` Ocap IPC (`fleet` / specialized IPC)**: Use **`capnp-rust 0.25.6`** (`capnp-rpc 0.25.1`, `capnp-futures 0.25.2`) selectively when **promise pipelining** or **zero-copy mmap/IPC** justifies isolating the `!Send` `tokio::task::LocalSet` reactor behind a channel boundary ([Cap'n Proto News](https://capnproto.org/news/), [capnp `message.rs` Source](https://docs.rs/crate/capnp/latest/source/src/message.rs)).
4. **Standard Enterprise / K8s / AuthZ Service Meshes**: Keep **gRPC / Tonic (Protobuf)** where third-party ecosystem compatibility (SpiceDB, OpenFGA, Envoy, OpenTelemetry) and multi-threaded `Send` Tokio handlers outweigh promise pipelining.

## 2. Protocol Selection Matrix

| Dimension                   | `capnp-rust 0.25.6` / `capnp-rpc 0.25.1`                                                                           | Cap'n Web (`cloudflare/capnweb`)                                                     | gRPC / Tonic (Protobuf)                                 | Iroh QUIC / `irpc`                                                |
| :-------------------------- | :----------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------- | :------------------------------------------------------ | :---------------------------------------------------------------- |
| **Wire Format & Schema**    | 64-bit word-aligned binary (`.capnp` schema; optional packing)                                                     | Schema-less JSON with array escapes for `Date` & capability stubs (TypeScript types) | Varint-encoded Protobuf (`.proto` schema) over HTTP/2   | Postcard/custom Rust framing over multiplexed QUIC streams        |
| **Promise Pipelining**      | Native (dependent calls collapse to **1 RTT**)                                                                     | Native (3+ chained calls in **1 RTT** over HTTP batch or WS)                         | No (1 RTT per dependent call; manual batching required) | App-layer choice (stream multiplexing avoids HoL, not pipelining) |
| **Zero-Copy Decode**        | Yes (in-place segment pointers; strict traversal limits mandatory)                                                 | No (JSON parse + JS object graph)                                                    | No (allocating Protobuf decode)                         | Depends on framing (`bytes`/zero-copy buffers for blobs)          |
| **Tokio `Send` Ergonomics** | **`!Send`** (`tokio::task::LocalSet` / single-threaded reactor; `Reader`/`Builder` are `Send`, RPC Vat is `!Send`) | Single-threaded JS/Workers isolate                                                   | Multi-threaded `Send + 'static` native                  | Multi-threaded `Send + 'static` native                            |
| **Capability / Auth Model** | Native object-capability (ocap) references + flow-controlled `-> stream`                                           | Bidirectional ocap stubs (client/server symmetric)                                   | Per-RPC metadata headers (JWT/mTLS); no ocap stubs      | Node-key Ed25519 TLS + UCAN/Meadowcap or app-layer auth           |
| **Best Fit in Our Stack**   | High-RTT ocap RPC & zero-copy IPC across `fleet`/homelab/`workerd`                                                 | Browser ↔ Cloudflare Workers (`Launchpad`/`Super`)                                   | Standard K8s/AuthZ/OTel integrations                    | NAT-traversed P2P transport & blob sync for `id`                  |

## 3. Wire Format, Concurrency & Security Mechanics

### 3.1 `capnp-rust` Zero-Copy Invariants, Security Limits & Canonicalization

- **Reader Security Defaults**: Because Cap'n Proto uses relative intra-segment offsets, a crafted message can alias multiple pointers onto the same words to cause exponential CPU amplification. `capnp`'s `DEFAULT_READER_OPTIONS` enforces `traversal_limit_in_words: Some(8 * 1024 * 1024)` (64 MiB of traversed words) and `nesting_limit: 64` ([capnp `message.rs` Source](https://docs.rs/crate/capnp/latest/source/src/message.rs)). For internet-facing `fleet` endpoints, tighten `traversal_limit_in_words` per message class rather than relying on the 64 MiB default.
- **Historical Memory-Safety Lesson (`CVE-2022-46149`)**: Even in Rust, unsafe pointer arithmetic inside zero-copy list-pointer copying (`set_list_pointer()` interacting with "munged" inline-composite list pointers) produced an out-of-bounds read fixed in `capnp 0.13.7`/`0.14.11`/`0.15.2` (and required C++ downstream recompilation because C++ headers inline layout checks) ([capnproto-rust OOB Postmortem](https://dwrensha.github.io/capnproto-rust/2022/11/30/out_of_bounds_memory_access_bug.html), [OX.Radar `CVE-2022-46149`](https://www.ox.security/ox-radar/cve/CVE-2022-46149/)). Always fuzz schema-bridging proxies and keep `capnp` current (`>= 0.25.6`).
- **Canonicalization Before Content Addressing**: Unpacked Cap'n Proto messages can contain non-zero slack or arbitrary multi-segment layouts, so raw bytes are **not** deterministic. Always use `message::Builder::set_root_canonical()` (single-copy) or `Reader::canonicalize()` (two-copy) before computing BLAKE3 hashes for `id`/Iroh/Willow storage ([capnp `message.rs` Source](https://docs.rs/crate/capnp/latest/source/src/message.rs)).
- **`!Send` `LocalSet` Bridging Pattern**: While `capnp::message::Reader` and `Builder` assert `Send` when their backing segments/allocators are `Send`, `capnp-rpc`'s `RpcSystem` runs on a single-threaded `tokio::task::LocalSet` ([capnp `message.rs` Source](https://docs.rs/crate/capnp/latest/source/src/message.rs), [Cap'n Proto Rust RPC Guide](https://dev.to/kushalj/capn-proto-rpc-at-the-speed-of-rust-part-2-of-2-3n3a)). In multi-threaded `fleet` daemons, isolate `RpcSystem` on a dedicated OS thread (or pinned `LocalSet` worker) and bridge commands/responses across bounded `tokio::sync::mpsc` / `oneshot` channels.

### 3.2 Cap'n Web Mechanics & Active 2026 Experimental Failure Modes

Introduced by Kenton Varda on Sep 22, 2025, Cap'n Web brings Cap'n Proto's bidirectional ocap and promise-pipelining model to browsers, Cloudflare Workers (`workerd`), Node.js, Bun, and Deno over HTTP batch (`newHttpBatchRpcSession`), WebSocket, and `postMessage()`—already powering Wrangler's remote bindings ([Cloudflare Cap'n Web Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [cloudflare/capnweb GitHub](https://github.com/cloudflare/capnweb)).

However, Cap'n Web remains explicitly **experimental** in late 2026, with four concrete operational failure modes tracked on its issue tracker ([cloudflare/capnweb Issues](https://github.com/cloudflare/capnweb/issues)):

1. **Bulk Stream Instability**: Open issues `#311`, `#303`, `#297`, and `#295` document `ReadableStream`/`WritableStream` forwarding failures, locked-stream hangs, and native `Promise` chains breaking same-session pipelining.
2. **Validation Overhead**: Issue `#320` reports multi-second overhead in `capnweb-validate` on large stub-free payloads due to union error construction and full stub walks.
3. **Long-Lived WebSocket Leaks & Hibernation**: Issue `#153` tracks client-side WebSocket session memory leaks, `#141` tracks duplicate export IDs on `exportStub()`, and `#36` (Cloudflare Durable Objects WebSocket Hibernation) remains open.
4. **No Turnkey Binary / Rust Bridge Yet**: Issues `#179` (Cap'n Proto bridge), `#181` (Cap'n Proto in Wasm), and `#309` (4-party capability equality) remain roadmap items; non-JS interop currently requires re-implementing the JSON wire protocol (as in Python's `py-capnweb`).

## 4. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: `capnp 0.25.6` / `capnp-rpc 0.25.1` packaging in Fedora 44/EPEL 9 (Aug 2026), `capnp` `DEFAULT_READER_OPTIONS` (`8 * 1024 * 1024` words, `nesting_limit: 64`), `set_root_canonical()` vs. `canonicalize()`, `CVE-2022-46149` list-pointer munging root cause, Cap'n Web Sep 22, 2025 release (`<10 kB` min+gzip, HTTP batch / WebSocket / `postMessage()`, Wrangler remote bindings), and live late-2026 `cloudflare/capnweb` issue numbers (`#36`, `#141`, `#153`, `#179`, `#181`, `#295`, `#297`, `#303`, `#309`, `#311`, `#320`) ([capnp `message.rs` Source](https://docs.rs/crate/capnp/latest/source/src/message.rs), [capnproto-rust OOB Postmortem](https://dwrensha.github.io/capnproto-rust/2022/11/30/out_of_bounds_memory_access_bug.html), [Cloudflare Cap'n Web Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [cloudflare/capnweb Issues](https://github.com/cloudflare/capnweb/issues)).
- **Vendor Claims**: Cloudflare highlights Cap'n Web's near-zero boilerplate and 1-RTT batch pipelining as a web-native successor to REST/GraphQL waterfalls for Workers and browser apps ([Cloudflare Cap'n Web Announcement](https://blog.cloudflare.com/capnweb-javascript-rpc-library/), [cloudflare/capnweb GitHub](https://github.com/cloudflare/capnweb)).
- **Speculation / Open Unknowns**: Timeline for stabilizing Cap'n Web Durable Object WebSocket Hibernation (`#36`) and an official Rust/Wasm Cap'n Proto ↔ Cap'n Web bridge (`#179`/`#181`), as well as exact throughput vs. latency crossover between `LocalSet`-bridged `capnp-rpc` and Tonic gRPC on our homelab cluster, remain unconfirmed and require benchmarking when adopting.

## 5. Cross-Platform, Wasm & Android Implications

- **Browsers & Wasm**: Cap'n Web runs natively in browsers and Web Workers (`postMessage()`), while pure-Rust `capnp 0.25.6` compiles cleanly to `wasm32` with zero C++ runtime (useful for sharing zero-copy binary schemas inside Wasm modules).
- **Android**: `capnp 0.25.6` and Iroh `irpc` both cross-compile cleanly to `aarch64-linux-android` in pure Rust; Cap'n Web has no official Rust/Kotlin client yet, so Android apps in `id` should stick to Iroh `irpc` (or standard HTTPS/gRPC) rather than speaking Cap'n Web directly.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`id`**: Keep P2P transport and modular RPC on **Iroh QUIC + `irpc`** with persistent **UCAN/Meadowcap** authorization for offline/cross-session delegation; if `id` stores Cap'n Proto snapshots in content-addressed blobs, mandate `set_root_canonical()` before BLAKE3 hashing.
- **`Launchpad` & `Super`**: Use **Cap'n Web** over HTTP batch for low-latency, multi-step browser ↔ Cloudflare Worker UI flows (keeping file/asset uploads on direct HTTP/R2 and avoiding long-lived unhibernated WebSockets until `#36`/`#153` close).
- **`Fleet`**: Default to **gRPC/Tonic** for standard Kubernetes/AuthZ/observability RPCs; reserve **`capnp-rust 0.25.6`** (isolated in a `LocalSet` worker thread with tightened `traversal_limit_in_words`) for high-RTT WAN control loops or zero-copy local IPC where 1-RTT promise pipelining measurably wins.
- **Roc**: Cap'n Proto's 64-bit word-aligned zero-copy layout is a natural FFI data boundary between Rust hosts and Roc platforms/apps without per-field marshaling allocations, provided the host validates `ReaderOptions` before passing pointers across the ABI.

## 7. Primary Citations

1. [Cap'n Proto News — Promise Pipelining, Streaming Flow Control & Security Advisories](https://capnproto.org/news/)
2. [capnp Rust Crate `src/message.rs` (`DEFAULT_READER_OPTIONS`, `set_root_canonical`, `Send` assertions) — Docs.rs](https://docs.rs/crate/capnp/latest/source/src/message.rs)
3. [capnproto-rust Postmortem: Out-of-Bounds Memory Access Bug (`CVE-2022-46149`)](https://dwrensha.github.io/capnproto-rust/2022/11/30/out_of_bounds_memory_access_bug.html)
4. [OX.Radar — `CVE-2022-46149` Advisory Overview](https://www.ox.security/ox-radar/cve/CVE-2022-46149/)
5. [Cap'n Web: A New RPC System for Browsers and Web Servers — Cloudflare Blog (Sep 22, 2025)](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)
6. [cloudflare/capnweb GitHub Repository](https://github.com/cloudflare/capnweb)
7. [cloudflare/capnweb GitHub Issue Tracker (Late 2026)](https://github.com/cloudflare/capnweb/issues)
8. [Fedora Packages — `rust-capnp-rpc 0.25.1` (Aug 2026)](https://packages.fedoraproject.org/pkgs/rust-capnp-rpc/rust-capnp-rpc-devel/fedora-44-updates.html)
9. [EPEL 9 — `rust-capnp 0.25.6` Package Metadata (Aug 2026)](https://www.rpmfind.net/linux/RPM/epel/9/s390x/Packages/r/rust-capnp+rpc_try-devel-0.25.6-1.el9.noarch.html)
10. [Cap'n Proto — RPC at the Speed of Rust (`LocalSet` Pattern)](https://dev.to/kushalj/capn-proto-rpc-at-the-speed-of-rust-part-2-of-2-3n3a)
