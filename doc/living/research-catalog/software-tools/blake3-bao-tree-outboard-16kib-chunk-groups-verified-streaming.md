---
slug: blake3-bao-tree-outboard-16kib-chunk-groups-verified-streaming
title: "BLAKE3 & bao-tree Verified Streaming (iroh-blobs): 16 KiB .obao4 Outboards, Partial Bitfields & Crash-Safe Writes"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - bao-tree-obao4-verified-nix-nar-streaming.md
  - iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md
---

# `BLAKE3` & `bao-tree` Verified Streaming (`iroh-blobs`): `16 KiB` `.obao4` Outboards, Partial Bitfields & Crash-Safe Writes

## Summary

**`BLAKE3`**'s built-in binary Merkle tree enables incremental, out-of-order **verified streaming** via `bao` and **`bao-tree`** (`iroh-blobs`). Real-world blob-store engineering (`iroh.computer`) reveals three crucial design choices: keeping raw data untouched with separate **16 KiB chunk-group outboards (`.obao4`)**, persisting a **validity bitfield** for multi-GB files, and ordering writes so **data and outboard never need per-chunk `fsync`**.

## Architecture & Evolution

- **Why `16 KiB` Chunk Groups (`.obao4`)**:
  - While reference `bao` stores Merkle hashes down to 1 KiB BLAKE3 leaves, `bao-tree` (`iroh-blobs`) stops the outboard at **`16 KiB` chunk groups** ($2^4$ KiB -> `.obao4` extension), slashing outboard disk/transfer overhead while keeping the raw data file completely unmodified so local apps can read/mmap it as-is.
- **Metadata & Partial-File State**:
  - Each BLAKE3 hash maps to `complete` or `partial`. Partial entries always live on disk (even below the inline threshold) and only learn their **verified file size** once the final chunk arrives.
- **Persistent Bitfield & Crash-Safe Write Ordering**:
  - Calling `bao_tree::valid_ranges` to re-verify multi-GB ML weights or disk images at startup takes minutes even with BLAKE3's speed.
  - Solution: persist three files (`<hash>.data`, `<hash>.outboard`, `<hash>.bitfield`), write verified data and outboard chunks in **any order without `fsync`**, and hold bitfield updates in memory until flushed cleanly—any crash-interrupted writes remain invisible until the bitfield records them.

## Design Trade-Offs & Failure Modes

- **Bitfield Drift Risk**: If a crash or external mutation modifies `<hash>.data` without updating `<hash>.bitfield`, stale bitfield bits could falsely mark corrupted ranges as valid unless verified on read or kept in store-owned directories (never user-owned paths).
- **16 KiB Verification Granularity**: Peers must receive a full 16 KiB chunk group before verifying its hash—negligible for blobs/NARs/weights, slightly coarser than 1 KiB for tiny random seeks.

## Cross-Platform, Wasm & Android Implications

- Pure Rust `blake3` + `bao-tree` compiles to `x86_64` (AVX2/AVX-512), `aarch64` (NEON), Android, and `wasm32` (`SIMD128`), enabling resumable verified downloads even in constrained clients.

## Concrete Relevance to `developing-today/code`

- **Nix Binary Cache & Artifact Delivery (`fleet`, `id`, Cloudflare R2)**: Apply **[`bao-tree` `.obao4` outboards for resumable verified Nix NAR and large-asset streaming](bao-tree-obao4-verified-nix-nar-streaming.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Separate data + `.obao4` 16 KiB chunk-group outboard design, `complete` vs. `partial` entry states (size verified only upon receiving last chunk), `bao-tree` `valid_ranges` startup bottleneck on giant ML models/disk images, and crash-safe unordered non-`fsync` data/outboard writes gated by an in-memory-buffered `<hash>.bitfield` are verified from `iroh.computer/blog/blob-store-design-challenges` (Mar 12, 2025).

## Primary Citations

- [Iroh Engineering — Blob Store Design Challenges (`bao-tree`, `.obao4` 16 KiB Chunk Groups & Crash-Safe Bitfields, Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
