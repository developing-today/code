---
slug: iroh-1-0-blobs-connection-pool-and-hash-acl-for-id
title: "Designing an Iroh 1.0 ConnectionPool & EventMask Hash-ACL Blob Server for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md
  - automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md
  - aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md
---

# Designing an `Iroh 1.0` `ConnectionPool` & `EventMask` Hash-ACL Blob Server for `id`

## Executive Summary

With **`iroh 1.0`** decoupling core QUIC transport (`n0-computer/iroh`, powered by `noq`) from standalone protocol repositories (`iroh-blobs`, `iroh-gossip`, `iroh-docs`), and **`iroh-blobs`** evolving from `0.95` through **`0.105.0`** (November 2026, extracting `ConnectionPool` into `iroh-util` in PR `#229`), `id` gains two primitives directly suited to multi-tenant peer blob replication: bounded **`ConnectionPool`** lifecycle management (`get_or_connect` + active-use `ConnectionRef` tracking) and **`EventMask`/`EventSender` provider-event hooks** (`BlobsProtocol::new(&store, Some(events))`) that gate every incoming `Get` request per 32-byte `BLAKE3` `Hash`. Pairing `EventMask` with `id`'s document-membership / ReBAC authorization graph closes the classic content-addressed "possession of hash implies read access" gap without inventing a custom wire protocol.

## Architecture, History & Evolution

1. **Monolithic Iroh -> Modular `iroh 1.0` Split (2024–2026)**:
   - Earlier `iroh` releases bundled blob transfer, gossip, and docs inside one crate and CLI. On the road to `iroh 1.0`, `n0` stripped `iroh` down to a pure public-key-dialed QUIC + NAT-traversal library (`Endpoint` + `Router::builder(endpoint).accept(ALPN, handler)`), moving `iroh-blobs` (`BLAKE3` verified streaming over QUIC streams), `iroh-gossip`, and `iroh-docs` into standalone repositories.
   - `iroh` transitioned its QUIC engine from upstream `quinn` to `noq` (maintaining authenticated encryption, concurrent prioritized streams, datagrams, and no head-of-line blocking).
2. **`iroh-blobs` `0.95` -> `0.105.0` API Stabilization**:
   - `iroh-blobs 0.95` (October 2025) introduced `ConnectionPool`, zero-copy `Bytes` request/response stream traits (`stop`/`reset`/`stopped`), and `irpc`-based provider events (`EventMask` + `EventSender`).
   - In `iroh-blobs 0.105.0` (November 2026), `ConnectionPool` graduated into `iroh-util` (`#229`, commit `d0ba8d8`), confirming its reuse across custom `id` ALPN protocols beyond blobs. Note that the `iroh-blobs` README still flags pre-1.0 rewrite branches as not yet production-certified compared to legacy `0.35`, so `id` must pin exact crate versions and gate upgrades behind integration tests.

## Mechanics, Protocols & State Models

### Wire Protocol & Request Lifecycle

- **Content Primitives**: A `Blob` is an untyped byte sequence addressed by its 32-byte `BLAKE3` `Hash`; a `HashSeq` is a blob whose payload is a contiguous sequence of 32-byte `BLAKE3` links (representing a manifest, directory tree, or CRDT chunk list).
- **Stream Flow**: The requester acquires a QUIC connection via `ConnectionPool::get_or_connect(endpoint_id)`, opens a bidirectional QUIC stream under `iroh_blobs::ALPN`, and writes a `Get` (or range-bounded `GetMany`) request naming a `Hash` and byte ranges. The provider runs `iroh_blobs::provider::handle_connection(connection, store, progress)`, emits a provider event filtered by `EventMask`, and—only on an `OK` authorization response—streams `BLAKE3`-verified Bao chunks back on the same QUIC stream.

### `EventMask` Hash-ACL State Machine for `id`

- **Authorization Hook (`limit_by_hash` Pattern)**: Passing `Some(EventSender)` into `BlobsProtocol::new(&store, Some(events))` with an `EventMask` subscribing to incoming `Get` requests forces every blob fetch through an async decision channel before any bytes leave the store.
- **Mapping Peer Identity + Hash to `id` ReBAC**:
  1. Extract the authenticated remote `EndpointId` (Ed25519 public key verified by QUIC TLS handshake—zero extra auth round-trip).
  2. Resolve `EndpointId` -> `id` principal/device record in a local lock-free cache (backed by `id` capability tokens or SpiceDB/Cedar local policy snapshot).
  3. Look up the requested `BLAKE3` `Hash` in an inverse index (`hash -> {doc_id, collection_id, visibility}`) maintained atomically when `id` writes blobs or `HashSeq` manifests.
  4. Return `OK` if the principal holds `read` permission on at least one owning document/collection (or if the hash is explicitly marked public); otherwise return `Err` immediately, terminating the stream without leaking whether the hash exists locally (`not-found` and `forbidden` should collapse to identical error codes to prevent hash-oracle probing).
- **`HashSeq` Authorization Subtlety**: Authorizing the root `HashSeq` hash is necessary but not sufficient if a peer later requests child chunk hashes directly. `id` must propagate document-ACL membership to every child hash referenced by a `HashSeq` (or issue short-lived peer-scoped hash allowlists upon `HashSeq` approval) so child blobs cannot be fetched after membership revocation.

### `ConnectionPool` Lifecycle & `ConnectionRef`

- `ConnectionPool` replaces ad-hoc `endpoint.connect()` calls with bounded connection reuse.
- Active transfers hold a `ConnectionRef` guard; the pool tracks in-use references so idle eviction (`idle_timeout`) and capacity pressure (`max_connections`) only close quiescent connections, never mid-stream blob transfers.
- Reusing `iroh-util`'s pool across `iroh-blobs` and custom `id` sync ALPNs prevents redundant QUIC handshakes and NAT hole-punching bursts when syncing both CRDT metadata and binary attachments.

## Benchmarks, Performance & Sizing Trade-Offs

Because `iroh-blobs` `0.95`–`0.105` exposes configurable pool parameters without publishing a universal mobile-vs-desktop benchmark suite, the sizing table below synthesizes verified protocol mechanics with engineering budgets for `id` (explicitly separating verified mechanics from recommended starting profiles):

| Environment Profile                      | Suggested `max_connections` | Suggested `idle_timeout` | Primary Constraint                            | Expected Trade-Off                                               |
| ---------------------------------------- | --------------------------- | ------------------------ | --------------------------------------------- | ---------------------------------------------------------------- |
| Desktop / Homelab Node (`id` daemon)     | `64`–`128`                  | `60s`–`180s`             | File descriptors, concurrent sync fanout      | Amortizes QUIC + hole-punch cost across bursty multi-doc syncs   |
| Mobile Android Foreground (`id` app)     | `8`–`16`                    | `15s`–`30s`              | Radio tail energy, NAT pinhole keepalives     | Lower memory/radio wakeups; occasional 1-RTT reconnect on idle   |
| Mobile Android Background / Doze         | `2`–`4`                     | `5s`–`10s`               | OS background execution limits, battery drain | Minimal keepalive chatter; relies on relay fallback if NAT drops |
| Fleet Relay / Sync Hub (`Super`/`Fleet`) | `512`–`2048`                | `30s`–`60s`              | Socket memory, per-peer ACL cache cardinality | High fan-in without unbounded FD exhaustion under peer churn     |

- **Zero-Copy Stream Overhead**: `iroh-blobs`'s `Bytes`-based stream traits avoid extra buffer copies in the default path and enable transparent wire-level compression (e.g., `sendme`-style wrappers) when `id` syncs uncompressed text/JSON blobs, while skipping compression for already-compressed media (WebP, Opus, Zstd).
- **ACL Lookup Latency Budget**: Because `EventMask` sits synchronously in the `Get` accept path before the first Bao chunk is sent, the `EndpointId + Hash -> bool` check must run from an in-memory cache (`< 50 us` p99) rather than a blocking network RPC to an external authz server.

## Design Trade-Offs & Failure Modes

- **Hash-Existence Oracle**: Returning distinct errors for "blob missing" vs. "peer unauthorized" lets an attacker probe whether a node holds a known `BLAKE3` hash (e.g., sensitive document hash). Always normalize denial and absence at the `EventMask` boundary.
- **Revocation Lag on Long-Lived Streams**: `EventMask` authorizes the `Get` request at stream start. For multi-gigabyte blobs, revoking a peer's access mid-transfer will not abort an already-approved stream unless `id` tracks active stream cancellation handles per `(EndpointId, doc_id)` and invokes stream `reset()`.
- **Pre-1.0 Crate Churn**: `iroh-blobs` explicitly warns that the `0.9x`–`0.10x` line is still maturing relative to `0.35`, with breaking API updates (`#229`, `#239`) landing between minor versions. Wrapping `BlobsProtocol` and `ConnectionPool` behind an internal `id-blob-transport` trait isolates downstream crates from upstream signature churn.
- **Event Channel Backpressure**: If the async task consuming `EventSender` stalls (e.g., waiting on a slow SQLite lock for hash-to-doc lookup), all incoming blob `Get` requests across all peers stall behind it. Run the ACL lookup on a dedicated non-blocking read pool with bounded queues and fail-closed timeouts.

## Cross-Platform, Wasm & Android Implications

- **Android (Mobile Battery & Network Handoffs)**: Switching between Wi-Fi and 5G invalidates UDP 5-tuples; `iroh`'s QUIC connection migration and relay fallback preserve sessions, but aggressive `idle_timeout` (`15s`–`30s` foreground) and tight `max_connections` (`8`–`16`) are essential to avoid holding cellular radios awake with QUIC `PING` keepalives.
- **Browser / WebAssembly (`Wasm`)**: Browsers cannot open raw UDP sockets for standard QUIC peer-to-peer hole-punching (`iroh` direct UDP). Wasm clients in `id` must connect over WebTransport / WebSocket relays or an edge gateway that terminates `iroh-blobs` on the server side (`Fleet` / Cloudflare edge) and enforces the exact same `Hash -> doc_id` ReBAC policy before streaming `BLAKE3`-verified ranges to the browser.
- **Desktop (Linux / macOS / Windows)**: Full native `noq` QUIC + `ConnectionPool` support; watch per-process `RLIMIT_NOFILE` when combining high `max_connections` with local `redb`/SQLite blob stores.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id`**: Primary consumer. Replaces ad-hoc blob replication with `BlobsProtocol` + `EventMask` wired to `id`'s document membership graph, using `ConnectionPool` (via `iroh-util`) to bound peer sockets on desktop and Android while keeping `BLAKE3` verified streaming end-to-end.
- **`Roc`**: ROC Arcade cartridge bundles and asset packs can be distributed content-addressed via `iroh-blobs` `HashSeq` manifests, using `EventMask` to separate public arcade catalog packs from private/unreleased developer builds.
- **`Launchpad`**: Local developer toolchains and preview artifact caches can fetch verified build blobs over LAN `iroh` connections with zero central S3 dependency during offline/homelab workflows.
- **`Super`**: Orchestrated multi-agent artifacts (large logs, patches, dataset snapshots) can be shared peer-to-peer across `Super` worker nodes with hash-scoped capability grants so workers only read blobs belonging to their assigned task graph.
- **`Fleet`**: Always-on `Fleet` sync hubs act as high-availability `iroh-blobs` providers (`max_connections: 512–2048`) bridging NAT-restricted mobile/Wasm clients and enforcing tenant-isolated `EventMask` ACLs across cluster nodes.

## Epistemic Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `iroh` core uses `noq` for QUIC connections and dials peers by public key, composing protocols via `Router::builder(endpoint).accept(ALPN, handler)` (`n0-computer/iroh` README).
  - `iroh-blobs` implements `BLAKE3` verified streaming for `Blob` and `HashSeq` payloads; `BlobsProtocol::new(&store, Option<EventSender>)` and `EventMask` enable per-`Hash` `Get` request approval (`limit_by_hash` example in `iroh-blobs 0.95` blog and `docs.rs/iroh-blobs`).
  - `iroh-blobs` `0.105.0` (November 2026) moved `ConnectionPool` to `iroh-util` (`#229`, commit `d0ba8d8`), and the `iroh-blobs` README notes the rewrite is not yet marked production-quality compared to `0.35`.
- **Vendor Claims**:
  - `n0` states `iroh-blobs` scales from kilobytes to terabytes and that `Bytes`-based stream traits avoid copies in the default case (`n0-computer/iroh` README and `iroh-blobs 0.95` blog).
  - `n0` projects that awaiting direct connections will evolve with upcoming QUIC multipath support.
- **Speculation / Design Recommendations**:
  - The specific `max_connections` and `idle_timeout` ranges in the sizing table (e.g., `8–16` connections / `15s–30s` on Android foreground) and the `< 50 us` p99 ACL cache target are engineering design budgets for `id`, not empirically measured `n0` benchmarks; they require field telemetry on Android and homelab nodes before locking defaults.

## Related Catalog Entries

- [`Iroh 1.0` & `iroh-blobs` `0.90`–`1.0`: Modular Protocol Split, `irpc` Namespaced Store, `ConnectionPool` & Hash-Gated Provider Events](iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive, Subduction & `Iroh 1.0` (Dec 2026)](automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [AWS `s2n-quic 1.93` Kani Formal Verification & QUIC DoS Advisories (2026)](aws-s2n-quic-193-2025-2026-rust-quic-kani-formal-verification-and-dec-2026-dos-advisories-2026.md)

## Primary Citations

- [Iroh Blog — `iroh-blobs 0.95` New Features (`ConnectionPool`, `EventMask`, Zero-Copy Streams)](https://www.iroh.computer/blog/iroh-blobs-0-95-new-features)
- [Iroh Blog — The Road to `iroh 1.0`](https://www.iroh.computer/blog/the-road-to-iroh-1-0)
- [Iroh Official Roadmap (`v1.0` Modular Protocol Split)](https://www.iroh.computer/roadmap)
- [GitHub — `n0-computer/iroh`](https://github.com/n0-computer/iroh)
- [GitHub — `n0-computer/iroh-blobs` & `CHANGELOG.md` (`v0.105.0`, `iroh-util` `#229`)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [Docs.rs — `iroh_blobs::BlobsProtocol`](https://docs.rs/iroh-blobs/latest/iroh_blobs/struct.BlobsProtocol.html)
- [Docs.rs — `iroh_blobs::provider::handle_connection`](https://docs.rs/iroh-blobs/latest/iroh_blobs/provider/fn.handle_connection.html)
