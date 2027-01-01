---
title: "Bab & WILLIAM3 vs. BLAKE3 / bao-tree Verified Streaming (2026)"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "bab"
  - "william3"
  - "blake3"
  - "bao-tree"
  - "willow"
  - "verified-streaming"
---

# Bab & WILLIAM3 vs. BLAKE3 / bao-tree Verified Streaming (2026)

## Executive Summary

**Bab** (created by Aljoscha Meyer under the Worm Blossom / Willow ecosystem with NLnet funding) is a hash-function-agnostic specification for **verified streaming**, **arbitrary subslice verification**, and **constant-size length proofs** over content-addressed bytestrings ([Bab Site](https://bab-hash.org/), [Bab Specification](https://bab-hash.org/spec), [Bab NLnet Announcement](https://aljoscha-meyer.de/posts/bab_funding/index.html)). While explicitly inspired by BLAKE3 and Bao, Bab's flagship instantiation—**`WILLIAM3`**—makes three targeted modifications to BLAKE3 so it can serve as a storage-oriented default payload hash for [Willow Confidential Sync](https://willowprotocol.org/specs/confidential-sync/index.html) and general peer-to-peer CAS systems.

This note complements our earlier BLAKE3 and `bao-tree` studies ([BLAKE3 1.8.0–1.8.9 & `bao-tree`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md), [`bao-tree` 16 KiB Outboard Bitfields & Willow'25](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)) and [Willow Protocol & Meadowcap Final Spec](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md).

## Architectural Comparison: Bab (`WILLIAM3`) vs. BLAKE3 (`bao-tree`)

| Dimension                    | BLAKE3 + `bao-tree` (Iroh)                                                                 | Bab + `WILLIAM3` (Willow / Worm Blossom)                                                                                                   | Engineering Trade-Off                                                                                                    |
| ---------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------ |
| Specification Scope          | Fixed to BLAKE3 compression function & 1 KiB leaf chunks (grouped to 16 KiB in `bao-tree`) | **Hash-function-agnostic** Merkle tree with **parameterized `chunk_size`** and `width` ([Bab Spec](https://bab-hash.org/spec))             | Bab can wrap conventional hashes (SHA-256, BLAKE2b) or use `WILLIAM3` (32-byte digest)                                   |
| Length Proof Size            | **Logarithmic** $O(\log N)$ in blob length                                                 | **Constant-size** $O(1)$ length proofs ([Bab NLnet Post](https://aljoscha-meyer.de/posts/bab_funding/index.html))                          | Peers can certify exact payload byte length before committing disk/RAM allocation                                        |
| Chunk Indices in Leaf Hash   | Included (`t` = chunk counter in BLAKE3)                                                   | **Omitted** (`No Chunk Indices`) ([Bab Spec](https://bab-hash.org/spec))                                                                   | Enables **deduplicated/cached subtree hashing for repeating substrings** at the cost of non-identical digests vs. BLAKE3 |
| Inner Node Length Binding    | BLAKE3 sets compression `t = 0` for parent nodes                                           | **`WILLIAM3` binds `t` to the 64-bit little-endian covered substring length** in `hash_inner(left, right, len, is_root)`                   | Directly enables constant-size length verification and stronger domain separation                                        |
| Domain Separation vs. BLAKE3 | Standard BLAKE3 `IV0..IV7`                                                                 | Distinct `WILLIAM3` `IV0..IV7` constants (`0xc88f633b`..`0x6b28a3ee`)                                                                      | Guarantees `WILLIAM3(x) != BLAKE3(x)` even for single-chunk inputs                                                       |
| Streaming Optimizations      | Combined/outboard pre-order trees; 16 KiB chunk groups in `iroh-blobs`                     | Explicitly formalizes **omitting left labels**, **omitting lower layers**, and **slice streaming** ([Bab Spec](https://bab-hash.org/spec)) | Smaller wire proofs on sequential and subslice transfers                                                                 |

## Technical Deep Dive

### 1. Why `WILLIAM3` Diverges from BLAKE3

Per Section 2 of the [Bab Specification](https://bab-hash.org/spec), `WILLIAM3` retains BLAKE3's 32-byte output width and compression core while making three deliberate changes:

1. **No chunk indices in leaf hashing**: Removing positional indices from `hash_chunk(chunk, is_root)` allows identical chunks and subtrees (common in zero-padded disk images, VM snapshots, or repetitive telemetry) to share hash computations.
2. **Length-bound inner vertices**: Instead of fixing `t = 0` on parent nodes, `WILLIAM3` passes the unsigned 64-bit little-endian byte length of the covered substring into `t` during `hash_inner`. Knowing the root digest + top-level children immediately certifies the exact byte length of the payload in $O(1)$ space.
3. **Distinct Initialization Vectors (`IV0`–`IV7`)**: `WILLIAM3` replaces BLAKE3's IVs with `0xc88f633b`, `0x4168fbf2`, `0x6ba32583`, `0xb0ff1847`, `0xac57e47d`, `0xa8931330`, `0x796a4645`, and `0x6b28a3ee` so single-chunk inputs can never collide across BLAKE3 and `WILLIAM3` namespaces.

### 2. Integration with Willow Confidential Sync

In [Willow Confidential Sync](https://willowprotocol.org/specs/confidential-sync/index.html), `DataSendEntry` and `DataSendPayload` messages stream transformed payload chunks over `DataChannel` starting at an arbitrary chunk `offset`. Because connections in mobile or mesh environments drop mid-transfer, a receiver must avoid persisting unverified bytes (both to prevent Byzantine corruption and to avoid storing unwanted/illegal payloads). Bab's interleaved verification proofs let a peer verify and persist each received prefix incrementally, then resume cleanly from another peer at the exact chunk offset ([Bab GitHub Page](https://worm-blossom.github.io/bab/)).

### 3. Ecosystem Maturity & Failure Modes

- **Maturity Gap**: BLAKE3 + `bao-tree` already powers production `iroh-blobs 0.105` with SIMD (AVX-512 / NEON / Wasm SIMD) and `redb` crash-consistent stores ([iroh-blobs 0.105 Refresh](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)). Bab/`WILLIAM3` is cleaner theoretically (especially for constant-size length proofs and repeating-substring deduplication) but has a much smaller third-party tooling footprint outside Willow.
- **Cross-Protocol Friction**: Adopting `WILLIAM3` for a Nix binary cache or `iroh-blobs` network would require dual-hashing alongside BLAKE3/SHA-256 unless all peers speak Bab.

## Concrete Relevance to `id`, `Fleet`, and Cloudflare/Nix

- **`id` (Willow Offline Sync)**: Use `WILLIAM3` when implementing Willow Confidential Sync payload channels so `id` mobile clients can verify exact payload lengths in $O(1)$ before allocating flash storage on interrupted transfers (see [Bab/WILLIAM3 & Willow Confidential Sync Starter](./bab-william3-length-proofs-and-willow-confidential-sync-for-id-starter.md)).
- **`Fleet` & Cloudflare Nix Binary Cache**: Keep **BLAKE3 + `bao-tree`** as the primary verified-streaming layer for `iroh-blobs` and Nix artifact distribution because `iroh-blobs 0.105` already ships battle-tested `bao-tree` stores and `irpc 1.0` transport bindings.

## References

- [Bab Specification (`bab-hash.org/spec`)](https://bab-hash.org/spec)
- [Bab Overview (`bab-hash.org`)](https://bab-hash.org/)
- [Bab GitHub Documentation (`worm-blossom.github.io/bab`)](https://worm-blossom.github.io/bab/)
- [Bab NLnet Funding & Design Overview (Aljoscha Meyer)](https://aljoscha-meyer.de/posts/bab_funding/index.html)
- [Willow Confidential Sync Specification](https://willowprotocol.org/specs/confidential-sync/index.html)
