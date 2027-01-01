# casync & desync (v1.0.4–v1.2.1, 2025–2026): Content-Defined Chunking (Buzhash & FastCDC), OCI Registry Chunk Stores, XChaCha20-Poly1305 Encryption, and Comparison vs. iroh-blobs / bao-tree for `id`, `Fleet`, and `Cloudflare/Nix`

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Status**: Researched (`r2` deep dive; producer-complete, statically audited)
- **Last Researched**: 2027-01-01
- **Next Refresh**: 2027-07-01
- **Related Tracking**: `Refs #20785`
- **Primary Targets**: `id`, `Fleet`, `Launchpad`, `Cloudflare/Nix`

## 1. Executive Summary

`casync` (Content-Addressable Data Synchronizer, introduced by Lennart Poettering under the `systemd` GitHub umbrella in 2017) combines `rsync`-style delta efficiency with `git`-style content-addressable storage over plain, CDN-friendly HTTP object stores. While upstream `systemd/casync` has had no public release since July 2017 and suffers from single-threaded seed hashing, non-parallel HTTP fetches, and no built-in encryption, **`folbricht/desync`**—an actively maintained BSD-3 Go reimplementation—has become the de facto production runtime (adopted by Valve/Collabora in SteamOS 3.6 + RAUC for atomic A/B OS updates).

Between August and December 2026, `desync` shipped a major architectural wave (**v1.0.4 through v1.2.1**, latest Dec 7, 2026): optional store-level **XChaCha20-Poly1305 / AES-256-GCM chunk encryption** (`#371`), **OCI container registry chunk and index stores** (`#284`, `#396`), pure-Go `zstd` dropping `cgo` (`#386`), byte-identical `casync` index generation (`#393`), adaptive concurrency (`-n -1`, `#433`), **up-front assembly planning with in-place target rearrangement** (`#323`), and **configurable chunking algorithms** including **FastCDC** alongside Buzhash (`#442`).

For `developing-today/code`, `casync`/`desync` occupies a distinct, complementary niche to [`iroh-blobs` / `bao-tree`](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md) and [`DASL`](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md):

- **Use CDC (`desync` / `FastCDC` + HTTP/R2/OCI)** for **versioned mutable images, OS/VM rootfs updates (`Fleet`), and Nix binary cache deduplication (`Cloudflare/Nix`)** where byte insertions shift offsets across versions and CDN edge caching matters more than peer-to-peer streaming proofs.
- **Use `iroh-blobs` + `bao-tree` (BLAKE3)** for **P2P verified streaming, partial range proofs, and untrusted peer swarms (`id`, `Super`)** where fixed 16 KiB Merkle chunks eliminate external index trust and enable immediate byte-level verification over QUIC.

## 2. Architecture, Wire Formats & History

### 2.1 `systemd/casync` Foundations (2017)

`casync` decomposes either a raw block/blob image or a deterministic directory serialization (`.catar`) into variable-sized chunks using a **Buzhash** rolling hash (default 64 KiB average, 16 KiB min, 256 KiB max), hashes each chunk with **SHA-512/256** (default since the July 2017 release for 64-bit CPU throughput; optional **SHA-256**), and compresses each chunk independently with **zstd** (default; optional `xz` or `gzip`).

Core file suffixes and roles ([systemd/casync README](https://github.com/systemd/casync/blob/master/README.md), [0pointer.net design post](https://0pointer.net/blog/casync-a-tool-for-distributing-file-system-images.html)):

- `.catar`: Deterministic linear directory-tree serialization (metadata-aware `tar` replacement supporting xattrs, ACLs, SELinux labels, and btrfs subvolume flags).
- `.caidx`: Chunk index referencing a `.catar` directory archive.
- `.caibx`: Chunk index referencing a raw blob or block device image.
- `.castr`: Chunk store directory partitioned by the first 4 hex digits of the chunk digest.
- `.cacnk`: Individual compressed chunk object (`<digest>.cacnk`).

Because index files contain only ordered `(offset, chunk_id)` tables and stores serve immutable `<digest>.cacnk` objects, any static HTTP server, S3/R2 bucket, or CDN caches chunks indefinitely without server-side delta computation.

### 2.2 `folbricht/desync` Evolution (v1.0.4–v1.2.1, Aug–Dec 2026)

`folbricht/desync` ([releases](https://github.com/folbricht/desync/releases)) re-engineered the `casync` model around multi-threaded chunking, concurrent HTTP/object-store I/O, and multi-store routing/caching/failover ([`docs/stores.md`](https://github.com/folbricht/desync/blob/master/docs/stores.md)):

| Release           | Date           | Key Capabilities & Fixes (Verified from GitHub Releases)                                                                                                                                                                                                                                                         |
| ----------------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **v1.0.4**        | Aug 4, 2026    | Optional chunk encryption (`#371`, XChaCha20-Poly1305 / AES-256-GCM); parallel chunker race fixes (`#370`, `#372`, `#373`); APFS sparse-file pre-allocation (`#361`); chunker hot-loop speedup (`#367`).                                                                                                         |
| **v1.1.0**        | Aug 23, 2026   | **OCI registry chunk store** backend (`#284`, `oras-go/v2`), storing each chunk as an OCI artifact (`application/vnd.desync.chunk.v1`).                                                                                                                                                                          |
| **v1.1.1**        | Aug 30, 2026   | Dropped `cgo` zstd for pure Go (`#386`); byte-identical `casync` index generation (`#393`); stopped marketing as a `casync` CLI drop-in (`#395`); `riscv64` and 32-bit ARM binaries (`#392`).                                                                                                                    |
| **v1.1.2–v1.1.4** | Sep 2–22, 2026 | Storing indexes directly in OCI registries (`#396`); NetBSD/OpenBSD/DragonFly support (`#403`); xattr preservation in `untar` (`#406`); digest feature flags in `.caidx`/`.catar` (`#435`, `#436`).                                                                                                              |
| **v1.1.5**        | Oct 17, 2026   | Adaptive concurrency (`-n -1`, `#433`); reflink zero-skipping and large-piece zero cloning (`#439`, `#440`); client TLS certs on HTTP stores (`#444`).                                                                                                                                                           |
| **v1.2.0**        | Dec 6, 2026    | **Up-front assembly planning & in-place target data rearrangement** (`#323`); **configurable chunking algorithms** including **FastCDC** (`#442`) + experimental segment-aware chunker (`#466`); modularized S3/GCS/SFTP/OCI store packages (`#450`); archive truncation/size bounds hardening (`#460`, `#461`). |
| **v1.2.1**        | Dec 7, 2026    | Copy-on-read state reset and panic fixes (`#470`, `#477`, `#479`); `gnu-tar` xattr support (`#472`); S3/GCS prune and server upload verification tests (`#475`, `#476`).                                                                                                                                         |

### 2.3 OCI Registry Store Design & Trade-Offs

In `desync`'s OCI store ([`docs/stores-oci.md`](https://github.com/folbricht/desync/blob/master/docs/stores-oci.md)), each chunk is uploaded as an OCI v1 image manifest (`artifactType: "application/vnd.desync.chunk.v1"`) tagged `<chunk_id>.cacnk` (or `<chunk_id>.cacnk.xchacha20-poly1305-<keyid>`).

- **Clever decoupling**: Because OCI blob digests are hardcoded to SHA-256, keeping the `desync` chunk ID in the _tag_ lets `desync` keep SHA-512/256 chunk IDs and verify ciphertext blobs independently—while preventing registry GC from reaping unreferenced blobs (required on registries like `ghcr.io`).
- **Operational cost**: Every chunk creates a distinct registry tag (noisy package UIs; requires a dedicated repo), and each chunk read costs **2 HTTP requests** (manifest by tag, then blob), existence costs **1**, and write costs **3**. Concurrent fetching hides latency, but a local cache (`-c`) is strongly recommended.

### 2.4 Buzhash vs. FastCDC

- **Buzhash** (used by `casync` and `desync` default): Portable byte-by-byte cyclic polynomial rolling hash; interoperable with `systemd/casync` and RAUC seeds, but slower per byte and produces a wider chunk-size variance.
- **FastCDC** ([Xia et al., USENIX ATC '16](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia); 2020 two-byte-rolling revision; pure-Rust [`fastcdc` v5.0.0](https://github.com/nlfiedler/fastcdc-rs)): Uses a Gear hash + chunk-size normalization (two-stage mask tightening below/above average size) to cut chunking CPU overhead significantly while tightening chunk-size distribution. Caveat: switching chunkers breaks cross-store deduplication with Buzhash-chunked archives—stores must standardize on one chunker per corpus.

## 3. Production Adoption, Benchmarks & Failure Modes

### 3.1 SteamOS 3.6 & RAUC Case Study

Collabora's May 2024 migration of SteamOS 3.6 atomic A/B updates from `casync` to `desync` + RAUC ([Collabora engineering report](https://www.collabora.com/news-and-blog/news-and-events/steamos-3-6-how-the-steam-deck-atomic-updates-are-improving.html)) documented concrete failure modes of upstream `casync` and verified gains from `desync`:

- **Upstream `casync` bottlenecks**: Single-threaded seed hashing consumed ~1 full minute at 100% of one CPU core on Steam Deck before downloading began; no parallel HTTP GETs without downstream patches; interrupted updates restarted from zero unless doubling seed-prep time.
- **`desync` measured impact (Collabora testing)**: **30%–50% faster end-to-end OS updates**, rapid resume after connection drops, fast pristine-image checks for factory reset, and low-cost download-size estimation.
- **RAUC trade-off** ([RAUC Advanced Docs](https://rauc.readthedocs.io/en/v1.14/advanced.html)): Since RAUC v1.6, RAUC also offers built-in HTTP(S) streaming with `block-hash-index` adaptive updates (avoiding an external `.castr` store and temporary chunk storage), but `block-hash-index` is block-only and cannot deduplicate across shifted byte offsets or directory trees the way `casync`/`desync` does.

### 3.2 Nix Binary Caches (`nix-casync` & `Attic`)

- **`flokli/nix-casync`** ([archived Jan 2023](https://github.com/flokli/nix-casync)): Demonstrated chunking decompressed Nix NARs into a `casync` store and reassembling on the fly, exposing a key Nix gotcha: `HEAD /nar/<filehash>.nar.zst` returns 404 when NARs are re-compressed dynamically, causing naive Nix clients to re-upload identical NARs.
- **`zhaofengli/attic`** ([GitHub](https://github.com/zhaofengli/attic), Apache-2.0, Rust): Evolved this concept into a multi-tenant, S3-compatible Nix binary cache with global FastCDC chunk deduplication, LRU garbage collection, and managed on-the-fly NAR signing—directly relevant to `Cloudflare/Nix` R2 binary cache cost control.

### 3.3 Security & Operational Failure Modes

1. **No built-in index authenticity**: Neither `.caibx` nor `.caidx` is cryptographically signed. Deployments **must** wrap indexes in external signatures (e.g., Cosign/Sigstore, SCITT/COSE receipts, or `age`/SSH/Ed25519 manifests; see [`sigstore-rekor-v2`](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md) and [`ietf-scitt-rfc9943`](./ietf-scitt-rfc9943-cose-receipts-rfc9942-and-scrapi-2026-tamper-evident-transparency-logs-ai-agent-receipts-vs-sigstore-rekor-v2-and-sigsum-for-id-launchpad-and-nix-cache-2026.md)).
2. **Cache poisoning & seed corruption**: In `desync`, a corrupted chunk in a local cache store fails the operation rather than silently skipping it (requiring `desync verify -r` to evict bad chunks). Mutable seed partitions (like Steam Deck users disabling read-only rootfs) invalidate pre-computed seed indexes, requiring up-front verification and fallback (addressed by `desync` `#323` and `#490`).
3. **Failover group semantics**: `desync`'s `store1|store2` failover groups treat a single missing chunk (404) as a full store failure and switch permanently with no automatic fail-back—grouped stores must hold identical chunk sets.
4. **Encrypted deduplication boundary**: Store-layer XChaCha20-Poly1305 encryption (`#371`) protects confidentiality on untrusted S3/R2/OCI hosts, but deduplication only holds among writers sharing the same key/nonce derivation; cross-tenant deduplication with per-tenant keys remains vulnerable to confirmation-of-a-file side channels unless carefully isolated.
5. **Garbage collection race**: Pruning shared `.castr` / S3 / OCI stores requires a complete, atomic snapshot of all live `.caidx`/`.caibx` indexes; concurrent uploads during `prune` can orphan or delete newly referenced chunks unless serialized.

## 4. Architectural Comparison: `casync`/`desync` vs. `iroh-blobs`/`bao-tree`, `DASL`, and `BitTorrent v2`

| Dimension                             | `casync` / `desync` v1.2.1                                                                                                       | `iroh-blobs` + `bao-tree`                       | `DASL` / `CARv1`                       | `BitTorrent v2` (BEP 52)            |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | -------------------------------------- | ----------------------------------- |
| **Chunking**                          | Variable CDC (Buzhash / FastCDC, ~16–256 KiB)                                                                                    | Fixed 16 KiB BLAKE3 Merkle groups               | Application-defined IPLD DAG blocks    | Fixed power-of-2 piece Merkle trees |
| **Hash Algorithm**                    | SHA-512/256 (default) or SHA-256                                                                                                 | BLAKE3 (SIMD/AVX-512/Wasm)                      | Multihash (typically SHA-256 / BLAKE3) | SHA-256 per-file Merkle roots       |
| **Cross-Version Byte-Shift Dedup**    | **Excellent** (CDC re-syncs after insertions)                                                                                    | None (fixed-offset shift invalidates tail)      | Only if chunked with CDC/Prolly trees  | None (fixed-offset pieces)          |
| **Verified Streaming (No Pre-Index)** | No (must trust/fetch `.caibx`/`.caidx` first)                                                                                    | **Yes** (outboard/inboard Bao slices)           | Partial (CID DAG walk)                 | Piece-level Merkle proofs           |
| **Transport & CDN Fit**               | Plain HTTP/S3/R2/GCS/OCI (ideal for CDNs)                                                                                        | P2P QUIC (Iroh) + HTTP gateways                 | HTTP/R2 streaming archives             | P2P uTP/TCP swarms                  |
| **Store-Layer Encryption**            | Optional XChaCha20-Poly1305 / AES-256-GCM                                                                                        | Application-layer (e.g., `age`/MLS)             | Application-layer                      | Transport-only (MSE)                |
| **Cross-Platform / Wasm / Android**   | Pure-Go static binaries (Linux/macOS/Win/BSD/ARM/RISC-V); no native Wasm/Android lib; Rust needs `fastcdc` + custom index reader | First-class Rust (`no_std`/Wasm/Android UniFFI) | Rust/JS/Wasm friendly                  | Rust (`rqbit`), C++, mobile         |

## 5. Cross-Platform, Wasm & Android Implications

- **`desync` (Go)**: Since v1.1.1 dropped `cgo` zstd, `desync` ships static, trimmed binaries across `linux/{amd64,arm64,armv6,armv7,riscv64}`, `darwin/{amd64,arm64}`, `windows`, and BSDs. However, Go binaries (~12–13 MB compressed) are awkward to embed inside Rust-first Android apps or browser Wasm runtimes.
- **Rust / Wasm / Android path**: For `id` or browser/mobile clients that only need CDC chunking or `.caibx` verification, pure-Rust **`fastcdc` v5.0.0** ([crates.io/crates/fastcdc](https://github.com/nlfiedler/fastcdc-rs)) provides deterministic `v2016` and `v2020` streaming/async APIs that compile cleanly to `wasm32` and Android ARM64. Pair `fastcdc` with BLAKE3 ([`blake3-180-to-189`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)) when interop with legacy `casync` SHA-512/256 stores is not required.

## 6. Concrete Relevance & Actionable Takeaways for `developing-today/code`

1. **`Fleet` (Immutable Host / Talos / VM Image Distribution)**: Use **`desync` v1.2.1** backed by **Cloudflare R2** (S3-compatible, zero egress) or an **OCI registry** with `-n -1` adaptive concurrency and up-front assembly planning (`#323`) for homelab/edge image rollouts. Always sign `.caibx`/`.caidx` indexes via Sigstore/SCITT before clients fetch chunks.
2. **`Cloudflare/Nix` Binary Cache**: Do **not** build a custom `nix-casync` server from scratch; evaluate **`Attic`** (Rust, FastCDC, S3/R2 backend, managed NAR signing) or pair R2 static NAR hosting with FastCDC chunking only when rebuild churn across large toolchains (Rust/Roc/LLVM) exceeds R2 storage budgets. Remember `nix-casync`'s `HEAD` 404 pitfall for compressed NAR paths.
3. **`id` & `Launchpad` (Hybrid Storage Boundary)**: Keep **`iroh-blobs` + `bao-tree`** as the primary P2P verified-streaming layer for `id` ([`bao-tree`](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md), [`bab-and-william3`](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)). Only introduce CDC (`fastcdc-rs`) at a higher snapshot/backup layer if `id` needs deduplicated archival of large mutable binary blobs (e.g., SQLite snapshots or media projects) into S3/R2/OCI cold stores—and wrap with `age` or XChaCha20-Poly1305 ([`age-v13-to-v140`](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md)).
4. **Fact vs. Claim Distinction**: Collabora's 30%–50% SteamOS speedup is a field measurement against upstream 2017 `casync`, not against `iroh-blobs` or `Attic`; OCI store 2-GET-per-chunk latency overhead is documented by `desync` upstream and must be benchmarked against direct R2 S3 GETs before adopting OCI as a primary chunk store.

## 7. Related Catalog Articles

- [Bao-Tree 16 KiB Outboard Bitfields & Willow25 Range Reconciliation (2026)](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
- [BLAKE3 1.8.0–1.8.9 & Bao-Tree Hardening (2026)](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [DASL / STAR Streaming Archives vs. CARv1 & Bao-Tree for `id` & Cloudflare R2 (2026)](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md)
- [BitTorrent v2 (BEP 52) & `rqbit` vs. `iroh-blobs` for `id`, `Fleet`, and `Nix` (2026)](./bittorrent-v2-bep52-and-rqbit-90-to-910-2025-2026-rust-utp-ipv6-remote-dos-fixes-deterministic-merkle-infohashes-vs-iroh-blobs-for-id-fleet-and-nix-2026.md)
- [NATS Object Store vs. `iroh-blobs` Artifact Sync Starter](./nats-object-store-vs-iroh-blobs-0105-artifact-sync-for-fleet-and-nix-starter.md)
- [RFC 9861 KangarooTwelve & TurboSHAKE vs. BLAKE3/Bao-Tree (2026)](./rfc-9861-kangarootwelve-kt128-kt256-and-turboshake-2025-2026-sakura-tree-hashing-zig-rust-zk-and-vs-blake3-bao-tree-for-id-iroh-and-nix-2026.md)
- [BAB & William3 vs. BLAKE3 Bao-Tree Verified Streaming (2026)](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)
- [`age` v1.3–v1.4.0 & `rage` Post-Quantum Encryption for `id`, `Fleet`, and `Nix` (2026)](./age-v13-to-v140-and-rage-2025-2026-post-quantum-default-mlkem768x25519-hpke-tagv2-detached-headers-decryptreaderat-and-plugin-cves-for-id-fleet-and-nix-2026.md)
- [Sigstore Rekor v2, Cosign v3 & TUF for `id`, `Launchpad`, and Nix Cache (2026)](./sigstore-rekor-v2-cosign-v3-tuf-and-sigstore-rs-2025-2026-tessera-tlog-tiles-rfc3161-tsa-bundles-wasm-drop-and-olpc-canonical-json-for-id-launchpad-and-nix-cache-2026.md)
- [IETF SCITT (RFC 9943) & COSE Receipts (RFC 9942) for `id`, `Launchpad`, and Nix Cache (2026)](./ietf-scitt-rfc9943-cose-receipts-rfc9942-and-scrapi-2026-tamper-evident-transparency-logs-ai-agent-receipts-vs-sigstore-rekor-v2-and-sigsum-for-id-launchpad-and-nix-cache-2026.md)

## 8. Primary Sources & Citations

- `systemd/casync` README & July 2017 Release Notes: https://github.com/systemd/casync/blob/master/README.md , https://github.com/systemd/casync/releases
- Lennart Poettering, _casync — A tool for distributing file system images_: https://0pointer.net/blog/casync-a-tool-for-distributing-file-system-images.html
- `folbricht/desync` Repository, Releases (v1.0.4–v1.2.1, Aug–Dec 2026), Store Architecture & OCI Store Spec: https://github.com/folbricht/desync , https://github.com/folbricht/desync/releases , https://github.com/folbricht/desync/blob/master/docs/stores.md , https://github.com/folbricht/desync/blob/master/docs/stores-oci.md
- Collabora, _SteamOS 3.6: How the Steam Deck atomic updates are improving_ (May 10, 2024): https://www.collabora.com/news-and-blog/news-and-events/steamos-3-6-how-the-steam-deck-atomic-updates-are-improving.html
- RAUC Documentation (v1.14 / latest — Adaptive Updates & casync): https://rauc.readthedocs.io/en/v1.14/advanced.html , https://github.com/rauc/rauc
- Xia et al., _FastCDC: A Fast and Efficient Content-Defined Chunking Approach for Data Deduplication_ (USENIX ATC '16): https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia
- `nlfiedler/fastcdc-rs` (`fastcdc` v5.0.0 pure-Rust crate): https://github.com/nlfiedler/fastcdc-rs , https://docs.rs/crate/fastcdc/latest/source/README.md
- `flokli/nix-casync` (archived Jan 2023) & `zhaofengli/attic`: https://github.com/flokli/nix-casync , https://github.com/zhaofengli/attic
