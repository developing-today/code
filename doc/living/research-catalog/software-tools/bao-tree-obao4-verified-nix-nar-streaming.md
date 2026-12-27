---
slug: bao-tree-obao4-verified-nix-nar-streaming
title: "Using bao-tree (.obao4 16 KiB Outboards) for Resumable Verified Nix NAR & Large-Asset Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - blake3-bao-tree-outboard-16kib-chunk-groups-verified-streaming.md
  - iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md
---

# Using `bao-tree` (`.obao4` 16 KiB Outboards) for Resumable Verified Nix NAR & Large-Asset Streaming

- **Revision**: `r2` (promoted deep research synthesis)
- **Tracking**: `Refs #20785`
- **Primary Citations**:
  - [Iroh Engineering — Blob Store Design Challenges (Rüdiger Klaehn, Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
  - [Cloudflare R2 Pricing & Operations Reference (Updated Dec 15, 2026)](https://developers.cloudflare.com/r2/pricing/)
  - [Introducing `nix-casync`: NAR & `.narinfo` Architecture (Florian Klink)](https://flokli.de/posts/2021-12-10-nix-casync-intro/)
  - [A Nix Binary Cache Specification (Farid Zakaria)](https://fzakaria.com/2021/08/12/a-nix-binary-cache-specification)

## 1. Executive Summary & Core Problem

Standard Nix binary caches verify integrity only **after downloading an entire `.nar.zst` / `.nar.xz` object** (checking `FileHash` on the compressed stream and `NarHash` after decompression). For multi-gigabyte derivations—toolchains, ROC/LLVM builds, game asset packs, container layers, and ML model weights hosted on Cloudflare R2—a single dropped connection or homelab node reboot mid-download wastes gigabytes of transfer and forces full re-verification.

Applying **`bao-tree`'s `.obao4` 16 KiB chunk-group Merkle outboard** and **crash-safe deferred bitfield protocol** from [`iroh-blobs`](https://www.iroh.computer/blog/blob-store-design-challenges) lets clients verify every 16 KiB slice on the fly, resume interrupted HTTP Range or P2P downloads without re-hashing gigabytes on startup, and keep the raw `.nar.zst` or asset blob untouched so existing Nix clients and OS `mmap` paths continue working unmodified.

## 2. Architecture & Mechanics: `.obao4` Sidecars + Hybrid Local Store

### 2.1 Why 16 KiB Chunk Groups (`.obao4`) Matter for R2 & Nix

Reference `bao` stores BLAKE3 Merkle parent hashes down to 1 KiB (`1024`-byte) chunks, which adds roughly **6.25% storage overhead** (64 bytes per parent node per 1 KiB leaf). `bao-tree` (`iroh-blobs`) stops the outboard at **`16 KiB` chunk groups** ($2^4$ KiB → `.obao4` extension), keeping the raw data file completely unmodified while cutting outboard overhead by $16 imes$ ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)):

- **Exact Outboard Overhead**: Each pair of 16 KiB chunk groups requires one 64-byte parent node (two 32-byte BLAKE3 hashes), yielding **~0.39% storage overhead** ($64 / 16{,}384$ bytes, plus an 8-byte length prefix).
  - A **100 MiB** compressed Nix NAR needs only **~400 KiB** for its `.obao4` sidecar.
  - A **10 GiB** ML weight file or container image needs only **~40 MiB** for its `.obao4` sidecar.
  - Any blob $\le 16 ext{ KiB}$ has a **0-byte outboard** and requires no `.obao4` sidecar at all.
- **Fast Corruption Detection**: A client notices corrupted or spoofed bytes after receiving **at most 16 KiB** of data, and learns the blob's approximate size within a factor of 2 after the first validated chunk (and exact verified size once the final chunk arrives).

### 2.2 Interaction with Nix `.narinfo` & Compression

Per [Nix binary cache specifications](https://fzakaria.com/2021/08/12/a-nix-binary-cache-specification) and [`nix-casync`](https://flokli.de/posts/2021-12-10-nix-casync-intro/), a `.narinfo` signature covers the store path, uncompressed **`NarHash`**, **`NarSize`**, and **`References`**—leaving transport compression (`FileHash`, `FileSize`, `Compression`) outside the cryptographic store-path signature:

- **Option A — `.obao4` Over the Stored `.nar.zst` Object (Zero Breaking Changes)**: Compute the BLAKE3 root hash and `.obao4` sidecar over the exact compressed `.nar.zst` bytes stored in R2 (`nar/<filehash>.nar.zst` + `nar/<filehash>.nar.zst.obao4`). Standard Nix clients ignore the `.obao4` sidecar and fetch normally; aware `fleet`/Launchpad downloaders fetch the small `.obao4` sidecar first, stream `.nar.zst` via HTTP `Range` requests with 16 KiB verified resume, and then pass the completed file to Nix for standard `NarHash` verification.
- **Option B — Seekable Zstd + Uncompressed `.obao4` (Random-Access Extraction)**: Using seekable zstd frames allows random-access decompression of sub-files inside large NARs, but requires a custom substituter (`nix-casync`-style) rather than stock Nix HTTP substitution. Option A is strictly simpler for drop-in R2 Nix binary caches.

### 2.3 Crash-Safe Bitfield Recovery on Homelab Reboots

Per [Iroh Engineering's analysis](https://www.iroh.computer/blog/blob-store-design-challenges), naive per-chunk persistence fails badly on real filesystems:

- **Why Per-Chunk `fsync` Kills Throughput**: At a typical 5 ms SSD `fsync`, syncing after every 1 KiB chunk caps downloads at **200 KB/s**; syncing after every 16 KiB chunk group caps downloads at **3.2 MB/s**.
- **Why `msync` / `FlushViewOfFile` Are Insufficient**: OS page caches can flush dirty pages to disk in arbitrary order even without explicit `msync` calls, risking a persisted `.bitfield` claiming chunks are valid when `.data` or `.obao4` blocks never reached disk.
- **The Deferred Bitfield Protocol**:
  1. Keep three files per incomplete large blob: `<hash>.data`, `<hash>.obao4`, and `<hash>.bitfield` (keeping tiny complete blobs $\le 16 ext{ KiB}$ inline in `redb` to avoid millions of tiny filesystem inodes).
  2. Write verified chunks to `.data` and hashes to `.obao4` in any order **without per-chunk `fsync`** (all chunk transitions are monotonic: absent → present, so concurrent multi-source downloads commute).
  3. Track newly validated chunk ranges **in memory only**.
  4. On a periodic checkpoint interval (e.g., every few seconds or every $N$ MiB), call `fsync` on `.data` and `.obao4` first, then write the dirty bitfield ranges and `fsync` `.bitfield`.
  5. After a crash or sudden power loss, `.bitfield` may lag slightly behind `.data`/`.obao4` (requiring re-downloading only the last checkpoint window), but **never falsely marks unpersisted bytes as valid**, avoiding multi-minute full-file `valid_ranges` BLAKE3 re-scans on multi-GB files.

## 3. Cloudflare R2 Economics & Range-Request Trade-Offs

Using verified [Cloudflare R2 pricing (updated Dec 15, 2026)](https://developers.cloudflare.com/r2/pricing/):

| Cost Dimension                  | Cloudflare R2 Standard Rate                                                                         | Impact of `.obao4` Sidecar Pattern                                                                                                                                 |
| :------------------------------ | :-------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Storage**                     | \$0.015/GB-month → **\$0.0185/GB-month** (Jan 1, 2027 new / Mar 15, 2027 existing PAYG); 10 GB free | Negligible: **+0.39%** (~40 MiB per 10 GiB of cached NARs/weights)                                                                                                 |
| **Class A Operations (Writes)** | \$4.50 / million (1M free/month)                                                                    | Doubles `PutObject` count for objects $> 16 ext{ KiB}$ (+1 write per `.obao4`), negligible for Nix caches                                                          |
| **Class B Operations (Reads)**  | \$0.36 / million (10M free/month); billable units round up                                          | **Primary tuning lever**: 1 `GetObject` for `.obao4` + 1 `GetObject` per HTTP `Range` request; coalesce ranges into 8–64 MiB windows (never 16 KiB HTTP requests!) |
| **Egress Bandwidth**            | **\$0.00 (Free)**; default up to 100 Gbps/account                                                   | Free re-fetches of small checkpoint windows on crash; zero egress penalty for P2P + R2 hybrid distribution                                                         |

**Key Economic Rule**: Never issue one HTTP `Range` request per 16 KiB chunk group against R2—downloading a 10 GiB file in 16 KiB requests would burn 655,360 Class B operations! Instead, fetch the `.obao4` sidecar in 1 Class B read, verify locally, and stream `.data` in **16–64 MiB contiguous HTTP `Range` requests** (only ~160–640 Class B reads for 10 GiB), verifying each 16 KiB chunk group in-memory as bytes arrive off the TCP/QUIC socket.

## 4. Failure Modes & Mitigations

1. **Orphaned `.obao4` Sidecars During Cache Garbage Collection**: Deleting a `.nar.zst` without deleting its `.obao4` leaks ~0.39% storage indefinitely. **Mitigation**: Derive `.obao4` keys deterministically (`<nar-key>.obao4`) and pair every R2 `DeleteObject` (free operation on R2) with its sidecar key, or run a periodic R2 lifecycle rule.
2. **Stale/Mismatched Sidecar on Mutable Keys**: If an object key is overwritten in place while a client holds an older `.obao4`, chunk verification will fail immediately at the first 16 KiB boundary. **Mitigation**: Use strictly content-addressed immutable keys (`nar/<hash>.nar.zst` + `nar/<hash>.nar.zst.obao4`) and pass `If-Match` / ETag on Range resumes.
3. **Temp-to-Data Cross-Filesystem Move Failure**: In `iroh-blobs`, staging large files in a temp directory on a different mount than the data directory breaks atomic `rename(2)` ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)). **Mitigation**: Always colocate the staging temp directory and `.data`/`.obao4` directory on the same ZFS/LVM/ext4 mount.
4. **Database Commit Bottleneck for Small Metadata**: Syncing `redb` or SQLite per blob caps ingestion at a few thousand ops/sec. **Mitigation**: Batch metadata commits across time/count windows and call explicit `sync` only at deployment/export boundaries.

## 5. Cross-Platform, WebAssembly & Android Implications

- **WebAssembly (Browser / Edge Launchpad Clients)**: BLAKE3 + `bao-tree` compiles cleanly to `wasm32-unknown-unknown`, letting browser-based Launchpad or ROC Arcade clients verify streamed `.wasm` game bundles or asset packs in 16 KiB increments before execution—without buffering a 200 MiB bundle in RAM first. Note that browser OPFS / IndexedDB lacks POSIX `fsync` ordering, so browser clients should checkpoint bitfields at transaction boundaries.
- **Android (`id` / Mobile Asset Sync)**: Mobile networks drop frequently; combining `.obao4` sidecars with 4–16 MiB HTTP Range requests over cellular/Wi-Fi lets Android clients resume large offline sync snapshots or game asset packs cleanly across app kills with minimal battery and bandwidth waste.
- **Linux / macOS / Windows (`fleet` & Homelab Nodes)**: Avoiding `mmap` write-ordering assumptions and using explicit `fsync(.data, .obao4)` → `fsync(.bitfield)` works uniformly across ext4, ZFS, APFS, and NTFS without hitting FAT32/EXT2 directory-inode limits (thanks to `redb` inline storage for blobs $\le 16 ext{ KiB}$).

## 6. Evidence Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts (Primary Docs)**:
  - `iroh-blobs` uses `16 KiB` ($2^4$ KiB) chunk groups (`.obao4`), 16 KiB inline threshold in `redb`, separate `.data`/`.obao4`/`.bitfield` files for large partial blobs, and periodic `fsync(data, outboard)` before writing+syncing `.bitfield` to avoid the 200 KB/s (1 KiB) or 3.2 MB/s (16 KiB) per-chunk `fsync` wall ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
  - Cloudflare R2 Standard storage pricing moves from \$0.015 to \$0.0185/GB-month (Jan 1, 2027 new / Mar 15, 2027 existing PAYG), with \$4.50/M Class A, \$0.36/M Class B, free `DeleteObject`, free egress, and 10 GB / 1M Class A / 10M Class B free tier ([Cloudflare R2 Pricing](https://developers.cloudflare.com/r2/pricing/)).
  - Nix `.narinfo` signatures bind store path, uncompressed `NarHash`, `NarSize`, and `References` ([`nix-casync`](https://flokli.de/posts/2021-12-10-nix-casync-intro/), [Nix Binary Cache Spec](https://fzakaria.com/2021/08/12/a-nix-binary-cache-specification)).
- **Vendor / Maintainer Claims**:
  - Iroh engineers state that the 16 KiB inline default "will rarely have to be changed in production" and note `fjall` (key-value separation) as a potential future alternative to `redb` for inline 16 KiB tables ([Iroh Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).
- **Speculation / Open Engineering Hypotheses**:
  - Optimal HTTP `Range` window size (16–64 MiB) and bitfield checkpoint cadence (e.g., every 2–5 seconds) for `developing-today/code`'s Cloudflare R2 Nix cache should be benchmarked on real homelab WAN links before hardcoding defaults in `fleet`.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Large Attachment & Snapshot Sync)**: Reuse `bao-tree` `.obao4` + deferred bitfields for resumable, content-addressed `id` blob attachments and backup snapshots synced over `iroh` or R2.
- **Roc (Toolchain & ROC Arcade Asset Distribution)**: Distribute large Roc compiler tarballs and ROC Arcade game asset packs with `.obao4` sidecars so players and builders get 16 KiB incremental verification and instant resume on spotty connections.
- **Launchpad (Artifact & Binary Cache Publishing)**: Extend Launchpad's Cloudflare R2 upload pipeline to emit `<artifact>.obao4` sidecars alongside any artifact $> 16 ext{ KiB}$ (only +0.39% storage cost) and publish the BLAKE3 root hash in release manifests.
- **Super (ML Weights & Container Layer Caching)**: Use `.obao4` + 32–64 MiB R2 Range windows + deferred bitfields for multi-GB model weights and VM disk images so homelab Threadripper nodes recover instantly after power-cycling without multi-minute BLAKE3 re-scans.
- **Fleet (Cloudflare R2 Nix Binary Cache)**: Adopt Option A (`.nar.zst` + `.nar.zst.obao4` sidecars on R2) to keep full backward compatibility with stock Nix substituters while giving Fleet node provisioners crash-safe, verified, resumable substitution at \$0 egress.

## 8. Related Research

- Parent `r2` deep dive: [`BLAKE3` & `bao-tree` Verified Streaming (`iroh-blobs`): `16 KiB` `.obao4` Outboards, Partial Bitfields & Crash-Safe Writes](./blake3-bao-tree-outboard-16kib-chunk-groups-verified-streaming.md)
- Transport companion: [`iroh` `1.0`–`1.4`: `noq` QUIC, BLAKE3 Verified Streaming & `irpc` (2026)](./iroh-1-0-to-1-4-noq-quic-blake3-verified-streaming-irpc-2026.md)
