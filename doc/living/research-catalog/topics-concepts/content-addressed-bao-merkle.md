---
created: 2026-12-23
last-modified: 2026-12-28
revision: 2
---

# Content-Addressed Bao & Merkle Verified Streaming

- **Status:** `r2` (Deep Research Article)
- **Category:** `topic-concept`
- **Lane:** `am-catalog-promotion-124951`
- **Tracking Issue(s):** `#29321`, `#28659`, `#28444`, `#27667`, `#20785`
- **Related Entries:** [`iroh.md`](../software-tools/iroh.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`signed-validators-offline-audit.md`](signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-28`

## 1. Executive Summary

**Bao** (built directly on **BLAKE3**'s binary Merkle tree) enables **verified streaming** and **random-access byte-range proofs** over arbitrarily large content-addressed blobs: a receiver holding only a 32-byte BLAKE3 root hash can verify every chunk or chunk-group as bytes arrive—over QUIC (`iroh-blobs`) or HTTP `206 Range` requests from Cloudflare R2—and fail closed on corruption before handing a single unverified byte to an application ([Bao HN Design Discussion by Jack O'Connor](https://news.ycombinator.com/item?id=22029618), [Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).

In production (`iroh-blobs` / `bao-tree`), storing the outboard Merkle tree at **16 KiB chunk-group granularity** instead of raw 1 KiB BLAKE3 leaves slashes sidecar storage overhead by **16x** (from ~6.25% down to ~0.39% of blob size) while guaranteeing corruption detection within at most 16 KiB of received data. For `developing-today/code`, Bao + BLAKE3 provides a unified integrity layer across `id-store` (`redb` metadata + flat/R2 blobs), `iroh-blobs` P2P sync (`#28444`), and verified `id-graph/v1` range reads (`#27692`).

## 2. History & Evolution

1. **Sequential Hashing & Early Merkle Trees (2005–2019)**: Flat hashes (SHA-256 in Git/Nix NAR) require downloading an entire artifact before verifying byte 0. BitTorrent BEP-30 and BitTorrent v2 introduced per-file SHA-256 Merkle trees, but required separate hash algorithms and fixed piece sizes divorced from the underlying digest function.
2. **BLAKE3 & Bao (2020)**: Jack O'Connor and the BLAKE3 authors designed BLAKE3 natively as a SIMD-parallel, left-leaning binary Merkle tree over `<= 1024`-byte (1 KiB) chunks with `is_root` domain separation on the final root compression, releasing `bao` simultaneously to expose combined, outboard, and slice verified streaming ([Jack O'Connor on Bao](https://news.ycombinator.com/item?id=22029618)).
3. **`bao-tree`, Chunk-Groups & Upstream BLAKE3 `hazmat` API (2023–2026)**: `n0-computer` built `bao-tree` for `iroh-blobs` to support configurable `2^k` chunk groups (defaulting to `16 KiB` = 16 BLAKE3 chunks) and partial/resumable downloads. In April 2025, upstream `blake3` added the official `hazmat` API for computing intermediate chaining values, allowing `iroh-blobs` to retire its custom BLAKE3 fork ([Iroh BLAKE3 `hazmat` API Post](https://www.iroh.computer/blog/blake3-hazmat-api)).

## 3. Architecture, Wire Mechanics & Tree Math

### 3.1 Binary Tree Structure & Encoding Modes

BLAKE3 divides an input blob into `<= 1024`-byte chunks, hashes each chunk into a 32-byte chaining value (CV), and pairs adjacent CVs upward into 64-byte parent nodes until a single 32-byte root hash (`is_root = true`) remains ([Iroh BLAKE3 `hazmat` API Post](https://www.iroh.computer/blog/blake3-hazmat-api)):

- **Combined encoding**: Interleaves 64-byte parent nodes in pre-order directly alongside data chunks so a single sequential stream is self-verifying (adds ~6.25% at 1 KiB leaves).
- **Outboard encoding (`.bao`)**: Stores only the flattened internal parent nodes in a separate sidecar file/object, keeping the primary data blob **bit-for-bit untouched** so OS page caches, media decoders, and HTTP `Range` clients can read it directly without stripping framing bytes ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Byte-Range Slice Proofs**: To prove a byte range `[offset, offset + len)`, the sender transmits `[u64 total_len]` followed by only the 64-byte parent nodes on the root-to-leaf path (`O(log N)` hashes) and the target chunk(s). For a 4 KiB blob (`chunk1..chunk4`), proving `chunk2` sends `[4096][root_parent][parent1][chunk2]`—the verifier checks `hash(root_parent) == root_hash`, `hash(parent1) == root_parent.left`, and `hash(chunk2) == parent1.right` before emitting `chunk2` ([Jack O'Connor on Bao](https://news.ycombinator.com/item?id=22029618)).

### 3.2 Chunk-Group Granularity & Storage Overhead

Truncating the stored outboard tree at `2^k` BLAKE3 chunks (a **chunk group**) trades slightly larger minimum verification units for dramatically smaller sidecar files and fewer random I/O seeks:

| Chunk-Group Size                | Chunks per Group | Outboard Overhead (% of Blob) | Outboard Size for 4 GiB Blob               | Max Unverified Bytes Before Failure |
| :------------------------------ | :--------------- | :---------------------------- | :----------------------------------------- | :---------------------------------- |
| `1 KiB` (raw `bao`)             | `1` (`2^0`)      | `~6.25%` (`64 B / 1024 B`)    | `~256 MiB` (parent tree; `128 MiB` leaves) | `1 KiB`                             |
| `16 KiB` (`iroh-blobs` default) | `16` (`2^4`)     | `~0.39%` (`64 B / 16384 B`)   | `~16 MiB`                                  | `16 KiB`                            |
| `64 KiB` (large-pack profile)   | `64` (`2^6`)     | `~0.10%` (`64 B / 65536 B`)   | `~4 MiB`                                   | `64 KiB`                            |

At `16 KiB` chunk groups, a `1 GiB` blob needs only `~4 MiB` of outboard metadata—small enough to cache in memory or fetch in 1–2 R2 HTTP `Range` calls while keeping worst-case bad-peer waste capped at `16 KiB`.

### 3.3 Persistent Blob Store Architecture (`redb` + Flat Files / R2)

As documented in `iroh.computer`'s blob-store engineering post ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)), storing individual 1 KiB or 16 KiB chunks as rows inside an embedded KV database (`redb`) works well for small inline blobs (`<= 64 KiB`) but severely degrades throughput on multi-gigabyte files due to B-tree write amplification and bypassing OS file-system read-ahead. The proven hybrid design:

1. **Inline small blobs** (`<= 16 KiB`, where the blob fits inside a single chunk group and requires **zero** outboard bytes) directly inside `redb`.
2. **Externalize large blobs** as immutable flat files on disk (or immutable R2 objects) alongside an outboard `.bao` file, storing only hash-to-path/state metadata in `redb`.

## 4. Comparison With Prior Art

| System                                | Hash Algorithm     | Streaming / Range Proofs              | Overhead (4 GiB)            | Notes                                                                   |
| :------------------------------------ | :----------------- | :------------------------------------ | :-------------------------- | :---------------------------------------------------------------------- |
| **BLAKE3 + `bao-tree` (16 KiB)**      | BLAKE3 (SIMD tree) | Yes (`O(log N)` byte-range slices)    | `~16 MiB` (`0.39%`)         | Single hash root; zero-copy outboard; `iroh-blobs` native               |
| **SHA-256 Leaf List (flat manifest)** | SHA-256            | Yes (requires full leaf list upfront) | `~8 MiB` (at 16 KiB leaves) | Must fetch entire leaf list before verifying first range; O(N) manifest |
| **BitTorrent v2 (BEP-52)**            | SHA-256 Merkle     | Yes (16 KiB blocks)                   | `~16 MiB`                   | Requires per-file piece alignment; slower without SHA-NI                |
| **Nix / NAR Flat Hash**               | SHA-256            | No (must buffer full archive)         | `32 B`                      | Cannot fail closed mid-stream or verify partial HTTP ranges             |

## 5. Failure Modes & Operational Gotchas

1. **Outboard / Blob Desynchronization**: Because outboard files live beside raw blobs, a partial write, truncated upload to R2, or garbage-collection race that deletes or mutates one without the other breaks slice generation. Always write content-addressed pairs atomically (upload `.bao` before publishing the root hash pointer, and GC only unreachable roots).
2. **Read Amplification on Tiny Graph Ranges (`#27692`)**: Fetching a 40-byte graph record from a 16 KiB chunk group requires downloading the full 16 KiB chunk group plus `O(log N)` parent hashes (~1–2 KiB for a 1 GiB pack) to recompute the group CV. Over Cloudflare R2, a single 16 KiB range read has almost identical latency to a 40-byte read, whereas multiple sequential round-trips for separate tree levels would destroy p95 latency—**coalesce or cache upper outboard tree levels** (the top 12–16 levels fit in `< 4 MiB` RAM) so every range fetch completes in **1 R2 round-trip**.
3. **Integrity Is Not Confidentiality or Freshness**: Content addressing proves a byte range matches a 32-byte root hash, not that the root hash is the _latest_ state or that bytes are encrypted. Mutable heads still require signed namespace leases (`id.ns.binding/v1` in [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md)), and private blobs must be encrypted (e.g., AEAD per chunk group) _before_ Bao hashing.
4. **Wasm & Browser SIMD Variance**: Pure-Rust `blake3` compiles cleanly to `wasm32-unknown-unknown` (and benefits from Wasm SIMD128 when enabled), but runs slower than native AVX2/NEON; keeping chunk groups at `16 KiB` ensures browser/Android WebView verification stays sub-millisecond per range without stalling the UI thread.

## 6. Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| :------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Verified Facts**               | BLAKE3 computes a binary Merkle tree over `<= 1024`-byte chunks with `is_root` domain separation; `bao` supports combined, outboard, and `O(log N)` byte-range slice proofs (~6.25% overhead at 1 KiB leaves); `iroh-blobs` / `bao-tree` stores outboards at 16 KiB chunk groups (noticing corruption within `<= 16 KiB`) and keeps large blobs on the filesystem while using `redb` for metadata; upstream `blake3` introduced the `hazmat` API in April 2025 enabling `iroh-blobs` to drop its BLAKE3 fork. |
| **Vendor / Author Claims**       | `n0-computer` reports that storing large blobs in a KV database (`redb`) is orders of magnitude slower for streaming playback than direct filesystem + outboard storage, and that 16 KiB chunk groups balance outboard size against corruption-detection granularity.                                                                                                                                                                                                                                         |
| **Speculation / Open Questions** | Exact p95 latency delta on Cloudflare R2 between caching the top 10–14 levels of a `bao-tree` outboard in a Cloudflare Worker/Durable Object vs. storing a flat SHA-256 leaf list for `id-graph/v1` `100M–1B` triple packs (`#27692`).                                                                                                                                                                                                                                                                        |

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` (`id-store`, `id-graph/v1`, `#27692`, `#28444`)**: Directly aligns `id-store`'s `redb` + R2 `id.blob/v1` `206 Range` streaming with `iroh-blobs` (`bao-tree` 16 KiB chunk groups). Caching the upper outboard levels in memory/Workers lets `id-explorer` hit the 40-byte graph range latency target in a single R2 range request while eliminating O(N) leaf-list downloads.
- **`Super` & `Launchpad`**: Verified streaming over HTTP `206 Range` lets browser and Android clients play media, load large game assets, or inspect graph slices progressively without buffering whole blobs or trusting CDN edges.
- **`Roc`**: Pure-functional `#28437` ROC Arcade cartridges and signed replay validators ([`signed-validators-offline-audit.md`](signed-validators-offline-audit.md)) can be content-addressed by a single 32-byte BLAKE3 root hash shared across `iroh`, R2, and local disk.
- **`Fleet`**: Build caches and Nix/container layer mirrors backed by R2 + Bao outboards can stream and verify only the requested byte ranges during CI hydration, failing closed immediately on corrupted mirrors.

## 8. Primary Citations

- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [Iroh Blog — The New BLAKE3 `hazmat` API (Apr 8, 2025)](https://www.iroh.computer/blog/blake3-hazmat-api)
- [Hacker News — Bao: A Verified Streaming Tool Based on BLAKE3 (Jack O'Connor `oconnor663`, Jan 2020)](https://news.ycombinator.com/item?id=22029618)

## Change Log

- `r2` (`2026-12-28`): Promoted to deep research article covering BLAKE3 `hazmat` API, `bao-tree` 16 KiB chunk-group math, `redb` + flat-file/R2 hybrid storage, comparison with SHA-256 leaf lists/BitTorrent v2/NAR, R2 upper-tree caching for `#27692`, and epistemic boundaries.
- `r1` (`2026-12-23`): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659`.
