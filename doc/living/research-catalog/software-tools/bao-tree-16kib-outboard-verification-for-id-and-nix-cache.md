---
slug: bao-tree-16kib-outboard-verification-for-id-and-nix-cache
title: "Applying bao-tree 16 KiB Outboards to id Blobs & Cloudflare R2 Nix Binary Cache Verification"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-01"
related_items:
  - blake3-hazmat-api-and-bao-tree-verified-streaming-outboards-2026.md
---

# Applying `bao-tree` `16 KiB` Outboards to `id` Blobs & Cloudflare R2 Nix Binary Cache Verification

- **Revision**: `r2` (Deep Research Promotion — `am-catalog-promotion-124951`)
- **Tracking**: `Refs #20785`, `Refs #28437`

## Executive Summary

Serial hashes (`SHA-256` on Nix `.nar` archives or plain `BLAKE3`) force clients to download an entire artifact before detecting corruption—a fatal latency and DoS weakness when streaming multi-hundred-megabyte Nix `.nar` closures from Cloudflare R2 or syncing large `id` blobs and `#28437` ROC Arcade asset packs over untrusted relays. Pairing **`blake3 >= 1.8.0`** (which upstreamed the `hazmat` non-root subtree hashing API) with **`bao-tree 0.17.0`** (`16 KiB` chunk-group outboards) keeps unmodified data files directly servable via standard HTTP `Range` requests while proving every byte within **`<= 16 KiB`** of corruption at just **~0.39% outboard storage overhead** (~4.0 MiB per 1 GiB, and **0 bytes** for files `<= 16 KiB`).

## 1. Outboard Overhead Math: `1 KiB` vs. `16 KiB` vs. `64 KiB` Chunk Groups

Because BLAKE3 is internally a binary Merkle tree over `1,024`-byte chunks, each internal parent node stores two `32`-byte chaining values (**`64` bytes**). For a file of size $S$ partitioned into $N = \lceil S / G \rceil$ chunk groups of size $G = 2^k \times 1024$ bytes, the outboard stores an `8`-byte little-endian length prefix plus `N - 1` internal parent nodes:

$$\text{OutboardBytes}(S, G) = \begin{cases} 0 & \text{if } S \le G \\ 8 + 64 \times (\lceil S / G \rceil - 1) & \text{if } S > G \end{cases}$$

| Artifact Class                                    | Typical Size | Classic `bao` (`1 KiB` group, `6.25%`) | `bao-tree` Default (`16 KiB` group, `0.39%`) | Coarse `bao-tree` (`64 KiB` group, `0.10%`) | Worst-Case Unverified Bytes Before Rejection |
| ------------------------------------------------- | ------------ | -------------------------------------- | -------------------------------------------- | ------------------------------------------- | -------------------------------------------- |
| **ROC Arcade cartridge / sprite pack (`#28437`)** | `16 KiB`     | `968 B`                                | **`0 B` (inline, no outboard)**              | `0 B`                                       | `<= 16 KiB`                                  |
| **Medium game asset / WASM bundle**               | `1 MiB`      | `65,480 B` (~64 KiB)                   | **`4,040 B` (~3.95 KiB)**                    | `968 B`                                     | `16 KiB` vs. `64 KiB`                        |
| **Typical Nix `.nar` package**                    | `64 MiB`     | `4.00 MiB`                             | **`256 KiB`**                                | `64 KiB`                                    | `16 KiB` vs. `64 KiB`                        |
| **Large Nix toolchain / ML / VM image**           | `1 GiB`      | `64.00 MiB`                            | **`4.00 MiB`**                               | `1.00 MiB`                                  | `16 KiB` vs. `64 KiB`                        |

- **Verified fact**: `bao-tree 0.17.0` (published October 22, 2026; MSRV `1.85.0`, ~4.5K SLoC) defaults to `16 KiB` chunk groups (`2^4` BLAKE3 chunks per group; configurable from `1 KiB` to `1024 KiB`), supports **non-overlapping range set queries** (e.g., `[0..1000, 5000..6000]` in a single proof), and provides both **pre-order** and **post-order** outboard layouts (post-order is optimal for append-only sync) ([bao-tree on crates.io](https://crates.io/crates/bao-tree); [n0-computer/abao](https://github.com/n0-computer/abao)).
- **Verified fact**: Upstream `blake3 >= 1.8.0` incorporates the non-root subtree hashing API (deprecating the legacy `n0-computer/iroh-blake3` fork), enabling parallel SIMD (`SSE2`/`SSE4.1`/`AVX2`/`AVX-512`/`NEON`) + `rayon` outboard construction ([n0-computer/iroh-blake3](https://github.com/n0-computer/iroh-blake3)).
- **Recommendation (`16 KiB` vs. `64 KiB`)**: Standardize on **`16 KiB` (`BlockSize::from_chunk_log(4)`)** everywhere. It matches `iroh-blobs`'s wire default (zero re-hashing when bridging P2P `iroh` and HTTP/R2), eliminates outboards entirely for tiny `<= 16 KiB` game sprites/metadata, adds only `4 MiB` per `1 GiB` for huge Nix `.nar` blobs, and caps worst-case bad-byte waste at `16 KiB` (4x tighter than `64 KiB` on high-latency mobile/edge links).

## 2. Verified HTTP `Range` Streaming from Cloudflare R2

Separating `<hash>.data` and `<hash>.outboard` unlocks **zero-re-encoding verified streaming over plain HTTP/CDN/R2**:

1. **Dual-object R2 layout**: Store the raw payload at `blobs/<b3hex>.data` (or existing `nar/<hash>.nar.zst`) and the pre-order outboard at `blobs/<b3hex>.bao16` (omitted when `size <= 16 KiB`). Because R2 allows `1,024`-byte keys and free egress, serving `.bao16` sidecars adds negligible storage cost (~0.39%).
2. **Range-proof fetch protocol**:
   - Client knows the trusted 32-byte `BLAKE3` root hash (from `id` metadata or a signed `.narinfo` extension field).
   - For a partial byte range `[start..end]`, align to `16 KiB` chunk-group boundaries `[g_start..g_end]`.
   - Fetch the required sibling-branch parent hashes from `.bao16` (small range or full `.bao16` cached locally since `256 KiB` covers a `64 MiB` `.nar`) and stream `Range: bytes=g_start..g_end` from `.data`.
   - Feed both into `bao-tree`'s `ResponseDecoder` / `decode_ranges`—any flipped bit or truncated CDN response fails immediately within `16 KiB` rather than after downloading gigabytes.
3. **Resumable local persistence (`<hash>.data` + `<hash>.outboard` + `<hash>.bitfield`)**: Following Iroh's three-file design ([Iroh Blog, Mar 12, 2025](https://www.iroh.computer/blog/blob-store-design-challenges)), persist verified chunk-group completion in a compact `<hash>.bitfield` so interrupted downloads never re-scan multi-gigabyte files with `valid_ranges` on restart.

## Failure Modes & Cross-Platform (Wasm / Android) Trade-Offs

1. **Inline B-Tree / LSM Write Amplification**: Storing `<= 16 KiB` inline blobs directly alongside small 32-byte keys inside a standard B-tree or LSM (`redb`/`SQLite`) degrades scan and compaction locality; Iroh notes KV-separation engines like `fjall` as a future mitigation ([Iroh Blog](https://www.iroh.computer/blog/blob-store-design-challenges)).
2. **Beta Cryptography Audit Status**: The upstream `bao` specification notes that Bao implementations remain **beta cryptography software not yet formally audited** ([n0-computer/abao](https://github.com/n0-computer/abao)). For Nix compatibility, keep Nix's signed `NarHash` (`sha256`) as the outer store-path authenticity anchor and treat `bao-tree` as an incremental streaming transport integrity layer until audited.
3. **Browser / Wasm Main-Thread Blocking**: Computing BLAKE3 outboards synchronously on the browser main thread stalls 60 fps UI/game frames; offload `bao-tree` hashing to a Web Worker (or yield between chunk groups, matching `iroh-blobs 0.104.1` `#323`) and leverage Wasm SIMD128 where available.
4. **R2 Cold-Start & Key-Write Constraints**: Cloudflare R2 enforces 1 concurrent write/sec per identical key and rounds Class B read ops in 1M-request increments. Prefer immutable content-addressed keys (`<b3hex>.data` + `<b3hex>.bao16`) and coalesce range fetches into `>= 256 KiB`–`1 MiB` HTTP `Range` requests so Class B request counts stay low.

## Fact vs. Claim vs. Speculation

- **Verified facts**: `bao-tree 0.17.0` MSRV `1.85.0`, `16 KiB` default chunk groups (`2^4` chunks), range-set queries, pre-/post-order outboards; `blake3 >= 1.8.0` upstreamed non-root subtree hashing; `64 B` per parent node yielding `0.39%` overhead at `16 KiB` vs. `6.25%` at `1 KiB`; Iroh's three-file `.data`/`.outboard`/`.bitfield` architecture and `<= 16 KiB` inline threshold; `bao` un-audited beta status ([crates.io/crates/bao-tree](https://crates.io/crates/bao-tree), [Iroh Blog](https://www.iroh.computer/blog/blob-store-design-challenges), [n0-computer/iroh-blake3](https://github.com/n0-computer/iroh-blake3), [n0-computer/abao](https://github.com/n0-computer/abao)).
- **Vendor / author claims**: Iroh's engineering post recommends `16 KiB` defaults for inline data/outboard thresholds as rarely needing production tuning and observes that re-verifying giant ML/disk images via `valid_ranges` is too slow even for BLAKE3 without a persisted bitfield.
- **Speculation / forward design**: Adding an optional `X-Bao16-Root` / `.bao16` sidecar to the `developing-today` Cloudflare R2 Nix binary cache will cut corrupted-NAR retry bandwidth by `>99%` on flaky mobile/WAN links while staying 100% backward-compatible with standard `nix` clients that ignore the sidecar.

## Concrete Relevance to `developing-today/code`

- **`id` (Blob store & sync)**: Standardize on `bao-tree 0.17.0` with `16 KiB` chunk groups so `id` blobs share bit-identical outboards across local `redb`/`fs-store`, P2P `iroh-blobs 0.105`, and HTTP/R2 mirrors without re-hashing.
- **`Fleet` (Cloudflare R2 Nix binary cache)**: Publish `.bao16` sidecars alongside `.nar.zst` objects in R2 so `Fleet` nodes and CI builders can stream-verify large closures incrementally and resume mid-download using `.bitfield` tracking.
- **`Launchpad` & Roc (`#28437` ROC Arcade Catalog)**: Small `<= 16 KiB` cartridge payloads require `0 B` outboard overhead, while larger audio/tilemap/Wasm packs stream progressively over HTTP `Range` into IndexedDB/OPFS with `<= 16 KiB` corruption detection.
- **`Super`**: Display chunk-group verification progress (`verified_groups / total_groups`) directly from `.bitfield` metadata in asset-sync and Nix-cache inspectors.

## Related Research

- [BLAKE3 `hazmat` API & `bao-tree` Verified Streaming Outboards (2026)](blake3-hazmat-api-and-bao-tree-verified-streaming-outboards-2026.md)
- [`iroh-blobs 0.105` `CrashConsistency` & Custom `Store::from_client` for `id`](../decentralization-and-protocols/iroh-blobs-0105-crash-consistency-and-custom-store-for-id-starter.md)

## Primary Sources

- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [crates.io — `bao-tree` `0.17.0` (Oct 22, 2026)](https://crates.io/crates/bao-tree)
- [n0-computer/iroh-blake3 — Upstream `blake3 1.8.0` Subtree Hashing Deprecation Notice (GitHub)](https://github.com/n0-computer/iroh-blake3)
- [n0-computer/abao — BLAKE3 Verified Streaming & Chunk-Group Overhead (GitHub)](https://github.com/n0-computer/abao)
