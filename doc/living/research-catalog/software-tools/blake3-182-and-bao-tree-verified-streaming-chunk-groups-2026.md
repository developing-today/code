---
slug: blake3-182-and-bao-tree-verified-streaming-chunk-groups-2026
title: "BLAKE3 1.8.2 & bao-tree (2025–2026): Verified Streaming, Multi-Range Queries, Post-Order Outboards & C2SP Spec"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - bao-tree-post-order-outboards-for-id-and-nix-cache.md
  - ../crosscutting/local-first-sync-and-p2p-relays.md
---

# `BLAKE3 1.8.2` & `bao-tree` (2025–2026): Verified Streaming, Multi-Range Queries, Post-Order Outboards & `C2SP` Spec

## Summary

**`BLAKE3`** (`1.8.2` Sep 2025 / `1.8.2.bcr.1` Feb 2026, specified in `C2SP`) combines a single-variant 256-bit Merkle-tree hash (`PRF`/`MAC`/`KDF`/`XOF`, SIMD across `SSE2`..`AVX-512`/`NEON`/`WASM` + `rayon`) with **`n0-computer/bao-tree`** (`Apache-2.0`/`MIT`)—extending classic `bao` verified streaming with **runtime-configurable chunk groups**, **multi-range queries** in one round trip, **post-order outboard formats** for append-only files, and domain-separated **keyed subtrees**.

## Architecture & Evolution

- **`BLAKE3` Core Properties**:
  - Internal Merkle tree enables massive SIMD + multi-thread parallelism (`b3sum` is an order of magnitude faster than `sha256sum` on multi-core desktops), immunity to length-extension attacks, and incremental verified streaming.
  - Explicitly **not** a password hash (too fast by design; use `Argon2` for passwords).
- **`bao-tree` Verified Streaming (`github.com/n0-computer/bao-tree`, `docs.rs/bao-tree`)**:
  - **Chunk Groups (`BlockSize = log2(group_size)`)**: Amortizes outboard Merkle-tree storage overhead for large blobs while retaining verified random-access slices.
  - **Multi-Range Queries**: Clients can request disjoint byte sets (e.g., `[0..1000, 5000..6000]`) in a single verified query (`round_up_to_chunks`, `ChunkRanges::all`).
  - **Pre-Order vs. Post-Order Outboards**: Supports custom and **post-order** outboards, which allow appending to a file without rewriting earlier outboard hashes.
  - **Domain Separation & Compatibility**: Provides `keyed_hash_subtree` / `keyed_parent_cv` (out-of-band 32-byte key); stays wire-compatible with classic `bao` when using block size `1024`, LE `u64` prefix, and single-range queries.

## Design Trade-Offs & Failure Modes

- **Chunk-Group Granularity vs. Outboard Size**: Larger chunk groups shrink outboard metadata dramatically but increase the minimum byte slice a peer must download to verify a random read.
- **Misuse as Password KDF**: Developers occasionally misuse fast `BLAKE3` KDF mode directly on low-entropy passwords instead of `Argon2`.

## Cross-Platform, Wasm & Android Implications

- Official `blake3` Rust crate ships `WASM` SIMD alongside `NEON` (Android/Apple Silicon) and runtime-dispatched x86 `AVX2`/`AVX-512`; `bao-tree` shares sync and async I/O cleanly across native and Wasm targets.

## Concrete Relevance to `developing-today/code`

- **`id` & Cloudflare Nix Binary Cache**: Evaluate **[`bao-tree` post-order outboards & multi-range verified streaming for `id` blobs and Nix cache chunks](bao-tree-post-order-outboards-for-id-and-nix-cache.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `BLAKE3 1.8.2` (Sep 2, 2025) / `1.8.2.bcr.1` (Feb 19, 2026), `C2SP` spec, SIMD targets (`SSE2`/`SSE4.1`/`AVX2`/`AVX-512`/`NEON`/`WASM` + `rayon`), `Argon2` password-hashing caveat, and `bao-tree` features (chunk groups, multi-range queries, post-order outboards, sync/async I/O, `keyed_hash_subtree`/`keyed_parent_cv`, `bao` wire compatibility at `1024`-byte blocks) are verified from Bazel Central Registry, `github.com/n0-computer/bao-tree`, and `docs.rs/bao-tree`.

## Primary Citations

- [GitHub — `n0-computer/bao-tree` (`BLAKE3` Verified Streaming with Chunk Groups & Post-Order Outboards)](https://github.com/n0-computer/bao-tree)
- [Docs.rs — `bao_tree` Crate API (`BlockSize`, `ChunkRanges`, `keyed_hash_subtree`)](https://docs.rs/bao-tree/latest/bao_tree/)
- [Bazel Central Registry — `blake3` (`1.8.2` / `1.8.2.bcr.1` & `C2SP` Spec Overview)](https://registry.bazel.build/modules/blake3/)
