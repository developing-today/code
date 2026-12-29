# `iroh-blobs` (v0.90 -> v0.105): `irpc` Sub-APIs, Hybrid Blob Stores & 16 KiB Bao Chunk Groups

- **Slug**: `iroh-blobs-0105-irpc-bao-chunk-groups`
- **Category**: `software-tools`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [`irpc` Unified Local/Remote RPC Framing](../protocols-standards/irpc-iroh-local-remote-rpc-framing.md)
  - [BLAKE3 Multi-Blob SIMD `hash_many` Optimization](../topics-concepts/blake3-simd-hash-many-small-blob-throughput.md)
  - [Iroh P2P Networking Stack](./iroh.md)
  - [id-wants-protocol](../protocols-standards/id-wants-protocol.md)

## 1. Executive Summary & Evolution (`0.35` -> `0.90` -> `0.105.0`)

**`iroh-blobs`** (`n0-computer`, MIT/Apache-2.0) is Iroh's content-addressed, BLAKE3/Bao verified-streaming blob transfer protocol over QUIC. Beginning with the **`v0.90` Canary Series** (July 2025) and continuing through **`v0.105.0`** (late 2026), the Iroh team executed a ground-up rewrite of both the filesystem and in-memory blob stores alongside a complete API redesign built on **`irpc`**.

The rewrite eliminated the awkward two-tier API split of `0.35.x` (where low-overhead operations were restricted to in-process Rust calls while remote operations used a separate RPC surface), replacing it with a single unified `irpc`-backed client partitioned into clean conceptual namespaces.

## 2. Architecture & Design Trade-offs

### Unified `irpc` Sub-API Design

Because verified blob transfer requires expressing partial byte ranges, multi-peer downloads, and garbage-collection retention pins ("tags"), a flat client quickly becomes unwieldy. `iroh-blobs` v0.90+ exposes lightweight newtype wrappers around an `irpc` client ([see starter draft](../protocols-standards/irpc-iroh-local-remote-rpc-framing.md)):

- **`tags`**: Permanent retention pins vs. ephemeral GC-eligible blobs.
- **`remote`**: Direct peer-to-peer fetch and query operations.
- **Multi-peer downloader**: Coordinated range downloads across multiple Iroh QUIC peers.
- **Per-blob & Store-wide sub-APIs**: Range reads, verified streaming export, and local store maintenance.

### Hybrid Storage & 16 KiB Bao Chunk Groups

Standard BLAKE3 uses 1 KiB leaf chunks, meaning a full Bao hash tree stored down to 1 KiB adds ~6.25% metadata overhead (`64 bytes / 1024 bytes`). `iroh-blobs` instead stores **Bao outboards down to 16 KiB chunk groups** (4 levels above the 1 KiB leaf):

- **Metadata Reduction**: Drops outboard hash-tree overhead by **16x** (to ~0.39% of blob size) while still allowing any 16 KiB range to be cryptographically verified on the fly during streaming.
- **Hybrid Small/Large Blob Layout**: Small blobs and their outboards are stored inline/compactly in an embedded database to avoid filesystem inode exhaustion, while large blobs stream directly from host files with separate outboard files.

### Trade-offs

- **16 KiB Verification Granularity**: A receiver must buffer up to 16 KiB (rather than 1 KiB) before verifying a single corrupted chunk—negligible for modern memory/NVMe, slightly coarser for ultra-constrained 64 KB IoT buffers.
- **Pre-1.0 Rapid Versioning**: Moving from `0.90` to `0.105.0` signals active pre-1.0 wire and API refinement; pin exact workspace versions in Cargo/Nix locks until `1.0` freezes.

## 3. Failure Modes & Security Considerations

- **Garbage Collection Races**: Unpinned blobs without an active `tags` entry can be swept by background GC while an application still holds a raw BLAKE3 hash; always create a temporary or named tag before handing hashes across async boundaries.
- **Partial-Blob Poisoning**: Because Bao verifies every 16 KiB chunk group against the root BLAKE3 hash immediately upon receipt, a Byzantine peer cannot poison a multi-peer download—bad chunks are rejected in constant time and the peer is penalized/disconnected.

## 4. Cross-Platform, Wasm & Android Implications

- **Android / Desktop**: Pure-Rust `iroh-blobs` + `quinn` compiles cleanly to `aarch64-linux-android` and desktop Linux/macOS/Windows via Nix/Cargo.
- **Browser / Wasm**: While BLAKE3/Bao verification compiles cleanly to Wasm, raw QUIC P2P sockets require a WebTransport/relay bridge in browsers.

## 5. Relevance to `developing-today/code` (`id`, `Launchpad`, `Fleet`, Nix Binary Cache)

- **Verified Nix / Artifact Sync (`Fleet` & Cloudflare Nix Cache)**: `iroh-blobs` 16 KiB Bao chunk groups + multi-peer downloads map directly onto P2P LAN/homelab caching of Nix store paths and ROC Arcade assets, eliminating redundant WAN downloads while cryptographically verifying every 16 KiB slice against its BLAKE3 root.
- **Clean `id-wants-protocol` Carrier**: Adopting `iroh-blobs`' `tags` + `irpc` pattern provides a ready-made content-addressed carrier for `id` attachments and Drive patch bundles.

## 6. Primary Citations & Links

- [Iroh Blog — `iroh-blobs` v0.90 Upgrade Guide (Jul 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- [Lib.rs Cryptography Index (`iroh-blobs v0.105.0`)](https://lib.rs/cryptography)
- [Blob Store Design Challenges — `iroh-blobs` 16 KiB Bao Outboards (Mar 2025)](https://swe.quest/articles/blob-store-design-challenges-ef7b8ecf63c3272d)
