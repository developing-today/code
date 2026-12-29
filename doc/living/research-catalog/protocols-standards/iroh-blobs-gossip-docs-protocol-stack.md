# Iroh Modular Protocol Stack: `iroh-blobs`, `iroh-gossip` & `iroh-docs`

- **Status**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Tracking**: `Refs #20785`

## 1. Scope & Architecture Overview

Built atop Iroh's direct QUIC + NAT hole-punching and relay layer ([Iroh](../software-tools/iroh.md)), Iroh decomposes P2P data primitives into independent, composable Rust crates—**`iroh-blobs`** (content-addressed BLAKE3/`bao-tree` verified streaming), **`iroh-gossip`** (topic-scoped epidemic broadcast trees), and **`iroh-docs`** (multi-author KV document synchronization)—all multiplexed over a single `iroh::Endpoint` via an ALPN-dispatching **`iroh::protocol::Router`** ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip), [Iroh Blog — Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).

Unlike monolithic IPFS daemons (which bundle DHT routing, IPLD codecs, bitswap, and HTTP gateways into one runtime), Iroh's modular design lets applications opt into only the protocols they need while reusing one encrypted QUIC socket and one `EndpointId` (Ed25519 public key) identity.

## 2. History & Evolution

- **From Monolithic `iroh` Node to Composable Protocol Crates (2024–2026)**: Early Iroh shipped a unified CLI/node combining blobs, docs, and networking. Number 0 refactored the stack so `iroh` itself is a focused QUIC connection/discovery/relay crate, while `iroh-blobs`, `iroh-gossip`, and `iroh-docs` became standalone crates implementing `ProtocolHandler` and registering their own TLS ALPN strings on `Router::builder(endpoint)` ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)).
- **Blob Store Redesign (2025)**: Number 0 documented major `iroh-blobs` storage lessons—balancing BLAKE3 outboard storage (`bao-tree` 16 KiB chunk groups), partial-blob resumption, garbage-collection tags, and zero-copy filesystem integration without corrupting concurrent downloads ([Iroh Blog — Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Browser / WebAssembly Expansion (`n0-computer/iroh#2799`)**: Starting in late 2024 and landing preliminary browser support in early 2025, Number 0 upstreamed `wasm32-unknown-unknown` compatibility into `quinn-proto` so the full end-to-end encrypted QUIC stack compiles to Wasm (`wasm-bindgen`) and tunnels over WebSocket connections to Iroh relays ([Iroh & the Web](https://www.iroh.computer/blog/iroh-and-the-web), [n0-computer/iroh#2799](https://github.com/n0-computer/iroh/issues/2799)).

## 3. Mechanics, Protocols & State Models

### 3.1 ALPN Multiplexing on a Single `iroh::Endpoint`

`iroh::protocol::Router` runs an accept loop on one `iroh::Endpoint` and inspects the negotiated TLS ALPN identifier on each incoming QUIC connection, dispatching it to the matching handler (`iroh_blobs::ALPN`, `iroh_gossip::ALPN`, `iroh_docs::ALPN`, or custom application ALPNs such as `id`'s own control/sync protocol) ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)). Because all protocols share the same `Endpoint`, NAT hole-punching, relay fallback, and connection migration happen once per peer pair rather than per subsystem.

### 3.2 Subsystem Comparison

| Crate             | Core Primitive                                       | Underlying Algorithm / Format                                                                                         | Consistency & Delivery Model                                              | Primary Use Case                                              |
| :---------------- | :--------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------ | :------------------------------------------------------------ |
| **`iroh-blobs`**  | Immutable byte streams & hash sequences              | BLAKE3 Merkle trees + `bao-tree` (16 KiB chunk-group outboards)                                                       | Cryptographically verified per-chunk; resumable partial downloads         | Large assets, snapshots, cartridge bundles, patch archives    |
| **`iroh-gossip`** | Unordered topic broadcast (`TopicId` = 32-byte hash) | **HyParView** (partial membership) + **PlumTree** (eager push tree + lazy `IHAVE`/`IWANT` repair)                     | Best-effort eventual delivery; no persistence or global ordering          | Live presence, doc-update notifications, ephemeral room state |
| **`iroh-docs`**   | Multi-author mutable KV namespaces                   | Signed `(namespace, author, key) -> (hash, len, timestamp)` entries + set reconciliation + `iroh-blobs` payload fetch | Eventual convergence (LWW per `(author, key)`), gossip-assisted live sync | Shared metadata indexes, collaborative workspace state        |

### 3.3 `iroh-gossip` Membership & Bootstrap

- **HyParView + PlumTree**: Each node maintains a small active view (TCP/QUIC neighbors) and a larger passive view for failure healing (HyParView), while PlumTree builds a low-redundancy spanning tree for eager payload pushes and falls back to lazy hash announcements (`IHAVE`/`IWANT`) to repair dropped messages without flooding the entire swarm ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)).
- **Scaling & Bootstrap**: A single `TopicId` scales to "a few thousand peers"; larger deployments should shard into scoped topics (one per workspace, room, or document). Peers bootstrap via hardcoded seeds, `EndpointTicket` out-of-band sharing, address lookup services, or rendezvous relay servers, and call `receiver.joined().await` before broadcasting so messages are not dropped into an empty neighborhood ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)).

## 4. Trade-Offs, Failure Modes & Performance Considerations

1. **Gossip Is Ephemeral, Not a Durable Log**: `iroh-gossip` does not persist history for offline peers or guarantee strict ordering. Broadcasting before `receiver.joined()` completes silently drops messages. Pair `iroh-gossip` with `iroh-docs` or a persistent CRDT/log (`Loro`, `Automerge`, or `id`'s own sync layer) for state recovery after disconnects.
2. **Mobile Background / Foreground Churn**: On Android/iOS, OS background suspension kills idle UDP sockets and freezes active HyParView links. On foreground resume, the peer must re-establish relay connectivity and re-join active gossip topics (using bootstrap peers or cached passive-view tickets) before assuming live updates are flowing.
3. **Outboard & Garbage-Collection Overhead in `iroh-blobs`**: `bao-tree` 16 KiB chunk groups shrink outboard overhead dramatically compared to 1 KiB chunks, but partial downloads and unreferenced blobs still accumulate on disk unless the application maintains explicit GC tags (`Tag`s) and bounds concurrent partial-blob storage ([Iroh Blog — Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
4. **Broadcast Amplification vs. Central Brokers**: Unlike Kafka/MQTT/Pulsar, gossip eliminates single points of failure at the cost of redundant control traffic (`IHAVE`/`IWANT`) and probabilistic delivery latency under high churn ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)).

## 5. Cross-Platform, Wasm & Android Implications

- **Native Rust & Android (`id`, `Super`)**: Full native QUIC with direct UDP hole-punching, mDNS local discovery, and automatic relay fallback works across Linux, macOS, Windows, and Android (`iroh-ffi` also exposes Python/Swift bindings) ([Iroh & the Web](https://www.iroh.computer/blog/iroh-and-the-web)).
- **Browser / WebAssembly (`wasm32-unknown-unknown` + `wasm-bindgen`)**: Browsers cannot open raw UDP sockets or accept incoming WebTransport connections, and outgoing WebTransport `serverCertificateHashes` carries long-term W3C standardization caveats (`w3c/webtransport#623`) ([n0-computer/iroh#2799](https://github.com/n0-computer/iroh/issues/2799)). Iroh solves this by compiling `quinn-proto` into Wasm and tunneling **end-to-end encrypted QUIC packets over WebSocket connections to Iroh relays** (`RelayMap::from_url`). Note:
  - Browser peers cannot punch direct UDP holes to native peers; traffic traverses the relay (still E2E-encrypted by QUIC).
  - Iroh's Wasm target specifically requires `wasm-bindgen` for browser runtimes and does **not** target bare `wasm32-wasi` or Cloudflare Workers without custom transport shims ([n0-computer/iroh#2799](https://github.com/n0-computer/iroh/issues/2799)).
  - Self-hosting a custom relay (`iroh-relay` with TLS/DNS) avoids depending on Number 0's default US/EU/Asia public relays.

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - `iroh-gossip` implements HyParView + PlumTree over `iroh::Endpoint`, registers via `Router::builder(endpoint).accept(iroh_gossip::ALPN, ...)`, uses 32-byte `TopicId`s, and documents single-topic scaling to a few thousand peers ([Iroh Docs — Gossip Broadcast](https://docs.iroh.computer/connecting/gossip)).
  - Iroh's browser Wasm support (`n0-computer/iroh#2799`) compiles QUIC (`quinn-proto`) to `wasm32-unknown-unknown` with `wasm-bindgen`, relays E2E-encrypted QUIC over WebSockets, and explicitly excludes bare `wasm32-wasi` ([n0-computer/iroh#2799](https://github.com/n0-computer/iroh/issues/2799)).
  - Custom relay URLs are configured via `RelayMap::from_url` / `RelayMap::from_nodes` ([n0-computer/iroh#2799](https://github.com/n0-computer/iroh/issues/2799)).
- **Vendor / Author Claims**:
  - Number 0 states that composing `iroh-blobs`, `iroh-gossip`, and `iroh-docs` over `Router` avoids monolithic IPFS daemon overhead while preserving verified streaming and E2E encryption across native and browser nodes ([Iroh & the Web](https://www.iroh.computer/blog/iroh-and-the-web), [Iroh Blog — Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Speculation & Unverified Hypotheses**:
  - Exact mobile battery drain and foreground reconnect latency of `iroh-gossip` under 50+ concurrent topics on Android Doze mode have not been benchmarked in `developing-today/code` and require a device-level harness.
  - Bridging a Cloudflare Worker edge service directly into an `iroh-gossip` swarm would likely require an HTTP/WebSocket bridge service running native `iroh` rather than running `iroh` inside the Worker isolate itself.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id`**: Directly validates `id`'s core transport architecture—multiplexing `iroh-blobs` (for verified content-addressed payloads and snapshots), `iroh-gossip` (for live workspace/presence/invalidation topics), and `id`'s custom ALPN protocols over a single `iroh::Endpoint` via `Router`. Use scoped `TopicId`s per workspace/document and self-hosted `RelayMap` endpoints for predictable latency and browser Wasm peer bridging.
- **`Launchpad`**: Because browser peers relay E2E-encrypted QUIC over WebSockets via `wasm-bindgen`, `Launchpad` web clients can talk directly to native `id` peers through a self-hosted `iroh-relay` without exposing plaintext to the relay.
- **`Super` & `Roc`**: `iroh-blobs` (`bao-tree` verified streaming) is an ideal distribution mechanism for immutable ROC Arcade cartridge bundles, ROM/asset packs, and deterministic replay blobs with resumable per-chunk verification.
- **`Fleet`**: Agent swarms and distributed build caches can use `iroh-blobs` for content-addressed artifact exchange and `iroh-gossip` for lightweight cluster presence/invalidation without operating a dedicated central message broker.

## 8. Related Catalog Entries

- [Iroh](../software-tools/iroh.md)
- [BLAKE3 Merkle Tree Hashing & Bao Verified Streaming](../protocols-standards/blake3-bao-verified-streaming-content-addressing.md)

## 9. Primary Citations

- [Iroh Docs — Gossip Broadcast (`iroh-gossip`, HyParView/PlumTree, `Router` ALPN)](https://docs.iroh.computer/connecting/gossip)
- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [Iroh Blog — Iroh and DAGs (Jul 4, 2024)](https://www.iroh.computer/blog/iroh-dag-sync)
- [Iroh Blog — Iroh & the Web (Jul 1, 2024)](https://www.iroh.computer/blog/iroh-and-the-web)
- [GitHub — Tracking: WebAssembly Support for Iroh (`n0-computer/iroh#2799`)](https://github.com/n0-computer/iroh/issues/2799)
