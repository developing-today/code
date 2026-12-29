# Iroh Modular Stack Production Gate: `iroh-gossip 0.103`, `iroh-blobs 0.105` vs `0.35`, `iroh-docs` (`redb`), and `BLAKE3 1.8.9` Hardening (Late 2026)

- **Catalog Lane:** Decentralization & Protocols (`lane2-b068`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Production-readiness gate across the modular Iroh protocol crates (`iroh`, `iroh-gossip 0.103.0`, `iroh-blobs 0.105.0` vs. `0.35`, `iroh-docs`) and the underlying `BLAKE3` (`1.8.0` → `1.8.9`) verified-streaming hash floor for `developing-today/code` (`id` / `fleet` / `super` / `atlas` / `launchpad`).

## Executive Summary

By late 2026, [n0-computer/iroh](https://github.com/n0-computer/iroh) has completed its split from a monolithic node daemon into a thin dial-by-public-key QUIC + NAT-traversal transport (`iroh`, built on `noq`, with `iroh-base`, `iroh-relay`, and `iroh-dns-server`) composed with independent ALPN protocol crates via `iroh::protocol::Router`. However, crate maturity across the `0.10x` modular generation is **asymmetric**:

1. **`iroh-blobs 0.105.0` is explicitly flagged non-production upstream.** The [n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs) README states verbatim: _"NOTE: this version of iroh-blobs is not yet considered production quality. For now, if you need production quality, use iroh-blobs 0.35."_ Any `developing-today/code` service requiring production blob sync must either pin the `0.35` production line or isolate `0.105` behind an experimental feature gate until upstream lifts the warning.
2. **`iroh-gossip 0.103.0` cleanly decouples protocol state from transport.** [n0-computer/iroh-gossip](https://github.com/n0-computer/iroh-gossip) implements HyParView + PlumTree epidemic broadcast trees split into a sans-I/O `proto` state machine (`experimental-proto-internals`, unstable API) and the default `net` Iroh transport adapter, requiring graceful `router.shutdown()` so peers promptly register node departures.
3. **`iroh-docs` separates metadata capability graphs from blob payload transfer.** [n0-computer/iroh-docs](https://github.com/n0-computer/iroh-docs) stores only 32-byte BLAKE3 hashes, byte lengths, and timestamps inside multi-dimensional `(NamespaceId, AuthorId, key)` KV replicas backed by single-file persistent `redb` (or in-memory) storage, delegating payload transfer to `iroh-blobs` and splitting write capability (`Namespace` keypair) from authorship (`Author` keypair).
4. **`BLAKE3 >= 1.8.9` is now a mandatory security and soundness floor.** Across [BLAKE3-team/BLAKE3 releases](https://github.com/BLAKE3-team/BLAKE3/releases/), `1.8.0` stabilized `blake3::hazmat` (retiring custom `iroh-blobs`/`bao` forks), `1.8.4` delivered ~20% WASM SIMD speedups and Rust 2024 edition (`MSRV 1.85`), `1.8.7` (Aug 20, 2026) removed the compromised `arrayref` crate dependency, `1.8.8` tightened short-input alignment (`#582`) and constant-time hex helpers, and `1.8.9` (Dec 2026) fixed out-of-bounds overreads in AVX2 and AVX-512 assembly that could segfault on unreadable adjacent memory pages.

## Modular Crate Matrix & Production Gate

| Component         | Upstream Line (Late 2026)                                                       | Core Architecture & Primitives                                                                                                 | Production Gate for `developing-today/code`                                                                                               | Primary Source                                                        |
| :---------------- | :------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| **`iroh` Core**   | Modular `noq` QUIC stack (`iroh`, `iroh-base`, `iroh-relay`, `iroh-dns-server`) | Dial-by-`EndpointId`, hole-punching + relay fallback, Pkarr/DNS at `dns.iroh.link`, ALPN `Router`                              | **Adopt** as transport base; run self-hosted `iroh-relay` for deterministic fleet fallback                                                | [n0-computer/iroh](https://github.com/n0-computer/iroh)               |
| **`iroh-gossip`** | `0.103.0` (Nov 2026, Apache-2.0/MIT)                                            | HyParView + PlumTree; sans-I/O `proto` (`experimental-proto-internals`) + `net` feature; 32-byte `TopicId`                     | **Adopt** default `net` API for control-plane fanout; do **not** pin unstable `experimental-proto-internals` in production crates         | [n0-computer/iroh-gossip](https://github.com/n0-computer/iroh-gossip) |
| **`iroh-blobs`**  | `0.105.0` (Nov 2026) vs. **`0.35`** (prod line)                                 | Single-stream QUIC BLAKE3 verified streaming, 32-byte `Link` hashes, `HashSeq`, `MemStore`, `BlobsProtocol`, `BlobTicket`      | **Split gate:** pin `0.35` for production artifact sync; gate `0.105` behind dev/staging feature flags until upstream clears prod warning | [n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs)   |
| **`iroh-docs`**   | 2026 modular repo (Apache-2.0/MIT)                                              | Multi-dimensional KV (`key`, `AuthorId`, `NamespaceId`), dual-keypair signing, `redb` single-file store + `iroh-blobs` offload | **Prototype / Stage** for small metadata & fleet config sync; validate `redb` compaction and `iroh-blobs` version alignment before prod   | [n0-computer/iroh-docs](https://github.com/n0-computer/iroh-docs)     |
| **`blake3`**      | **`1.8.9`** (Dec 2026 floor)                                                    | `blake3::hazmat`, `wasm32_simd`, `no_std` x86 detection, `b3sum` mmap fallback, AVX2/AVX-512 asm                               | **Mandatory minimum `>= 1.8.9`** across Cargo workspaces (`Cargo.lock` audit for `arrayref` removal and AVX2/AVX-512 page-boundary fix)   | [BLAKE3 Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)    |

## Deep Dive: Transport, Gossip, Blobs, and Docs Composition

### 1. ALPN Composition & Lifecycle Discipline (`iroh` + `iroh-gossip 0.103.0`)

`iroh` exposes an ALPN-multiplexed `Router` so multiple protocols share one `Endpoint` and NAT traversal state:

- **Registration:** Mount `Router::builder(endpoint).accept(iroh_gossip::ALPN, gossip)` alongside blob and doc handlers so a single QUIC connection amortizes hole-punching and relay fallback ([n0-computer/iroh-gossip](https://github.com/n0-computer/iroh-gossip)).
- **Swarm Bootstrap:** Topics are addressed by a 32-byte `TopicId` and joined with `bootstrap_peers: Vec<EndpointId>`. Broadcasts flow through `sender.broadcast(...)` over the PlumTree spanning tree maintained atop HyParView partial views.
- **Shutdown Contract:** Call `router.shutdown()` on graceful exit rather than dropping the endpoint abruptly; upstream notes that graceful shutdown notifies active neighbors so gossip trees heal immediately instead of waiting for liveness timeouts ([n0-computer/iroh-gossip](https://github.com/n0-computer/iroh-gossip)).
- **Sans-I/O Boundary:** The `proto` state machine is separable from Iroh's networking layer (`net` default feature), which is valuable for deterministic simulation testing, but `experimental-proto-internals` carries no semver stability guarantee.

### 2. The `iroh-blobs 0.105.0` vs. `0.35` Production Split

[n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs) streams arbitrary byte ranges over a single QUIC stream using BLAKE3 Merkle verification (powered by `blake3::hazmat` rather than forked hash crates; see [iroh.computer/blog/blake3-hazmat-api](https://www.iroh.computer/blog/blake3-hazmat-api)). Collections are modeled via `HashSeq` (a blob storing a packed sequence of 32-byte BLAKE3 `Link` hashes) and shared out-of-band via `BlobTicket`.

Because `0.105.0` is explicitly marked **not yet production quality** by n0, `developing-today/code` should enforce a two-track dependency policy:

- **Production Track (`fleet` / `atlas` artifact distribution):** Stay on `iroh-blobs 0.35` (or NATS JetStream Object Store where centralized cluster durability is preferred; see sibling comparison below) until `iroh-blobs` removes the non-production disclaimer.
- **Integration / Lab Track (`super` / `launchpad` prototypes):** Exercise `iroh-blobs 0.105` with `MemStore` and `BlobsProtocol` in isolated crates to track API churn without blocking production releases.

### 3. `iroh-docs` Capability Model & `redb` Persistence

[n0-computer/iroh-docs](https://github.com/n0-computer/iroh-docs) cleanly decouples **mutable key-value indexing** from **immutable content transport**:

- **Entry Layout:** Each `Entry` is keyed by `(NamespaceId, AuthorId, key)` and stores only the 32-byte BLAKE3 content hash, byte size, and timestamp. Actual payloads move out-of-band over `iroh-blobs`, keeping sync metadata compact even for large binary assets.
- **Dual-Keypair Authorization:** Every write requires both the **Namespace key** (acts as a bearer write capability; its public key is `NamespaceId`) and an **Author key** (identifies the writer; its public key is `AuthorId`). Because `Namespace` keys grant write access to anyone holding them, treat `Namespace` secret material as a scoped capability token—never embed it in public client bundles.
- **Storage Backend:** `iroh-docs` ships a generic storage trait with an in-memory backend for ephemeral tests and a single-file persistent **`redb`** backend suitable for edge nodes and desktop/mobile local-first replicas.

### 4. `BLAKE3` `1.8.0` → `1.8.9` Security, Supply-Chain & Performance Audit

Every verified-streaming and content-addressed crate in `developing-today/code` (`iroh-blobs`, `bao-tree`, Willow range reconciliation, local content stores) transitively depends on `blake3`. The `1.8.x` sequence ([BLAKE3 Releases](https://github.com/BLAKE3-team/BLAKE3/releases/)) establishes a strict upgrade floor:

| Release                    | Key Change                                                                                                                                                         | Operational Impact                                                                                                       |
| :------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------- |
| **`1.8.0`** (Mar 2025)     | Added official `blake3::hazmat` API replacing deprecated `guts`                                                                                                    | Eliminated custom BLAKE3 forks in `iroh-blobs` and `bao` ([iroh blog](https://www.iroh.computer/blog/blake3-hazmat-api)) |
| **`1.8.4`**                | Rust 2024 edition (`MSRV 1.85`), `digest` v0.10 → v0.11 (`traits-preview`), ~20% `wasm32_simd` speedup, `no_std` x86 detection, Miri `wrapping_add` fixes (`#507`) | Faster browser/WASM hashing and cleaner `no_std` + Miri verification; requires Rust `>= 1.85`                            |
| **`1.8.6`**                | `update_mmap` / `update_mmap_rayon` (`b3sum`) use `seek` instead of `metadata` length and tolerate `mmap` failures                                                 | Fixes hashing on Linux block devices reporting length `0` and Windows `NUL`                                              |
| **`1.8.7`** (Aug 2026)     | **Removed `arrayref` dependency** following crates.io owner account compromise                                                                                     | **High-priority supply-chain fix:** ensure `Cargo.lock` resolves `blake3 >= 1.8.7` and drops `arrayref`                  |
| **`1.8.8`** (Nov/Dec 2026) | Alignment optimizations for consistent short-input perf (`#582`), `blake3_xof_many_avx512` soundness fix, constant-time `Hash::to_hex`/`from_hex`                  | Predictable latency on small RPC/key hashes and safer hex serialization                                                  |
| **`1.8.9`** (Dec 2026)     | Fixed out-of-bounds overreads in AVX2 and AVX-512 assembly implementations                                                                                         | **Crash/UB prevention:** eliminates rare segfaults when hashed buffers end at an unreadable guard page                   |

## Actionable Recommendations for `developing-today/code`

1. **Enforce `blake3 >= 1.8.9` in workspace `Cargo.toml` / `Cargo.lock`:** Add a CI check (`cargo deny` or lockfile gate) rejecting `blake3 < 1.8.9` and ensuring the compromised `arrayref` crate is absent from all Rust dependency trees.
2. **Gate `iroh-blobs 0.105` vs. `0.35` explicitly in workspace manifests:** Document the upstream non-production warning in any crate adopting `0.105`, and keep production blob-distribution paths on `iroh-blobs 0.35` (or NATS JetStream Object Store where appropriate) until n0 clears the production gate.
3. **Standardize `router.shutdown()` in `iroh-gossip` services:** Wrap `iroh::protocol::Router` in a structured shutdown hook (`SIGTERM`/`SIGINT` handler) so `fleet` and `super` peers cleanly depart HyParView/PlumTree overlays.
4. **Scope `iroh-docs` `Namespace` keys per trust domain:** Pair `iroh-docs` `redb` persistence with explicit key-rotation/capability scoping rather than sharing a single `Namespace` write key across untrusted clients.

## Related Research Catalog Entries

- [Iroh 1.0 Modular Protocols: Gossip, Blobs, Docs (2026 Refresh)](./iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh.md)
- [noq QUIC & Iroh Blobs 1.0 Modular P2P Transport Refresh (2026)](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
- [BLAKE3 1.8.0–1.8.9 & Bao-Tree: Hazmat API, WASM SIMD, Supply-Chain & AVX-512 Hardening (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [NATS 2.15 JetStream Object Store vs. Iroh Blobs 0.105 Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
- [Bao-Tree 16 KiB Outboard Bitfields & Willow25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
