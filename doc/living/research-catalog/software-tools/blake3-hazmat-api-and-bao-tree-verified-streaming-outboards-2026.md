---
slug: blake3-hazmat-api-and-bao-tree-verified-streaming-outboards-2026
title: "BLAKE3 hazmat API & bao-tree Verified Streaming (16 KiB Chunk Groups, Keyed Subtrees & Filesystem vs. redb Blob Stores)"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md
---

# `BLAKE3` `hazmat` API & `bao-tree` Verified Streaming (`16 KiB` Chunk Groups, Keyed Subtrees & Filesystem vs. `redb` Blob Stores)

## Summary

Because **`BLAKE3`** is inherently a binary Merkle tree over `1 KiB` chunks with root-flag domain separation, it uniquely supports **verified streaming**—letting a receiver detect corrupted or tampered bytes _before_ downloading a multi-gigabyte file. Upstream `BLAKE3`'s **`hazmat` API** (`parent_cv`, `ChunkState`) allowed `iroh-blobs` to retire its forked `blake3` crate (eliminating symbol collisions), while **`bao-tree`** scales verified streaming to production blob stores by storing flattened **outboards** at **`16 KiB` chunk-group granularity** alongside raw OS-filesystem files.

## Architecture & Evolution

- **Upstream `BLAKE3` `hazmat` API**:
  - Exposes `parent_cv` and `ChunkState` for computing intermediate chaining values vs. root-flagged hashes—retiring custom forks and keeping downstream crates synced with upstream SIMD improvements.
  - Because misusing chaining values vs. root flags silently produces invalid hashes, the API is explicitly gated under `hazmat` with warnings.
- **`bao-tree` Outboards & Chunk Groups (`docs.rs/bao-tree`)**:
  - Stores two separate artifacts per `BLAKE3` hash: the untouched raw data file + a flattened Merkle **outboard**.
  - While classic `bao` stores hashes down to every `1024`-byte chunk, `iroh-blobs` uses `bao-tree` with **`16 KiB` chunk groups** (and Go ports like `nfltr/blake3` use up to `256 KiB` groups), shrinking outboard storage ~16x while still detecting any tampered byte within **`<= 16 KiB`**!
  - Supports arbitrary multi-range byte/chunk requests (`round_up_to_chunks`), mandatory validation on decode (no insecure skip mode), and domain-separated **`keyed_hash_subtree`** / **`keyed_parent_cv`** (`&[u8; 32]` out-of-band key).
- **Blob Store Storage Architecture (`redb` vs. OS Filesystem)**:
  - Storing large blobs chunk-by-chunk inside an embedded KV database (`redb`) incurs per-chunk overhead and blocks direct OS file playback/zero-copy reads; production stores keep metadata/indexes in `redb` and large payloads as direct OS files paired with outboard + availability bitfield files.

## Design Trade-Offs & Failure Modes

- **Chunk-Group Size vs. Verification Granularity**: Larger chunk groups shrink outboards and metadata I/O, but increase the unverified byte window before a malicious peer is caught (`16 KiB` is `iroh-blobs`'s sweet spot).
- **Outboard Synchronization**: Mutating a raw file in-place without regenerating its outboard invalidates verified streaming; content-addressed immutable files avoid this class of corruption.

## Cross-Platform, Wasm & Android Implications

- Pure Rust (`blake3` + `bao-tree`) with SIMD acceleration on `x86_64` (AVX2/AVX-512), `aarch64` (NEON), and Wasm fallback—ideal for content-addressed `id` blobs, `#28437` game assets, and Cloudflare R2 / Nix binary cache streaming verification.

## Concrete Relevance to `developing-today/code`

- **Verified Asset & Cache Streaming**: Evaluate **[`bao-tree` `16 KiB` outboards for `id` blobs & Cloudflare Nix binary cache verification](bao-tree-16kib-outboard-verification-for-id-and-nix-cache.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Upstream `BLAKE3` `hazmat` API (`parent_cv`, `ChunkState`, fork retirement), `bao-tree` `16 KiB` chunk groups vs. `1024`-byte classic `bao`, `keyed_hash_subtree`/`keyed_parent_cv`, and `redb` vs. direct OS filesystem blob-store trade-offs are verified from `iroh.computer/blog/` (Mar–Apr 2025) and `docs.rs/bao-tree`.

## Primary Citations

- [Iroh Blog — The New `BLAKE3` `hazmat` API (Retiring the Fork, Apr 8, 2025)](https://www.iroh.computer/blog/blake3-hazmat-api)
- [Iroh Blog — Blob Store Design Challenges (`16 KiB` Chunk Groups & `redb` vs. Filesystem, Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [Docs.rs — `bao_tree` Crate (Outboards, Ranges & Keyed Subtrees)](https://docs.rs/bao-tree/latest/bao_tree/)
