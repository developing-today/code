# XET Content-Addressable Storage Protocol (`draft-denis-xet-06`, Dec 2026): Gearhash CDC, Keyed BLAKE3 Xorbs/Shards, Global Dedup Privacy, and Comparison with `iroh-blobs` / `bao-tree` for `id`, `fleet`, and Cloudflare/Nix

- **Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b234-v1`)
- **Epic:** `Refs #20785`
- **Snapshot Date:** 2027-01-01
- **Spec Status:** Active individual IETF Internet-Draft ([`draft-denis-xet-06`](https://datatracker.ietf.org/doc/draft-denis-xet/)), authored by Frank Denis (Independent Contributor), last updated `2026-12-14`, expires `2027-06-17`. Intended status: Informational (no IETF consensus / formal standing; not endorsed by the IETF). Source and issue tracker: `https://github.com/jedisct1/draft-denis-xet`.

## Related Catalog Entries

- [`blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
- [`bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md`](./bab-and-william3-vs-blake3-bao-tree-verified-streaming-2026.md)
- [`iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md`](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
- [`nats-object-store-vs-iroh-blobs-0105-artifact-sync-for-fleet-and-nix-starter.md`](./nats-object-store-vs-iroh-blobs-0105-artifact-sync-for-fleet-and-nix-starter.md)
- [`willow-transfer-protocol-wtp-oct-2026-bab-verifiable-slices-relative-meadowcap-and-iroh-willow-2026.md`](./willow-transfer-protocol-wtp-oct-2026-bab-verifiable-slices-relative-meadowcap-and-iroh-willow-2026.md)
- [`wnfs-030-webnative-file-system-private-forest-hamt-rsa-nameaccumulator-skip-ratchet-and-car-mirror-vs-iroh-willow-and-keyhive-for-id-2026.md`](./wnfs-030-webnative-file-system-private-forest-hamt-rsa-nameaccumulator-skip-ratchet-and-car-mirror-vs-iroh-willow-and-keyhive-for-id-2026.md)
- [`trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md`](./trillian-tessera-c2sp-tlog-tiles-transparent-keyservers-and-static-object-storage-2026.md)

## Executive Summary

**XET** (`draft-denis-xet-06`, Dec 14, 2026) specifies a deterministic, chunk-level content-addressable storage (CAS) protocol originally invented by Hailey Johnson and Yucheng Low at Hugging Face for large ML models and datasets, generalized here for containers, versioned binaries, and CDN-backed artifact distribution. Its default and currently sole algorithm suite, **`XET-BLAKE3-GEARHASH-LZ4`**, pairs **Gearhash** content-defined chunking (64 KiB target, 8–128 KiB bounds), **keyed BLAKE3** with domain-separated 32-byte keys, a **variable fan-out Merkle tree** (mean branching factor 4, max 9 children), and **LZ4 Frame / `ByteGrouping4LZ4`** compression packed inside immutable **xorbs** (≤ 64 MiB uncompressed, ≤ 8,192 chunks) indexed by binary **shards**.

For `developing-today/code`, XET fills a complementary niche alongside [`iroh-blobs` / `bao-tree`](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md): `bao-tree` optimizes _outboard-verified P2P streaming of whole immutable blobs_, while XET optimizes _cross-file / cross-repository deduplication and partial HTTP `Range` reconstruction over standard object storage and CDNs_ (such as Cloudflare R2 + edge-authenticated Workers).

## Architecture & Default Suite (`XET-BLAKE3-GEARHASH-LZ4`)

XET separates data transfer from metadata registration into six upload steps (**chunk → dedup → xorb formation → xorb upload → shard formation → shard upload**) and five download steps (**query reconstruction → parse terms → fetch xorb byte ranges → extract/decompress chunks → assemble file**). All xorbs referenced by a shard must finish uploading before the shard is registered.

### Content-Defined Chunking (Gearhash)

- `TARGET_CHUNK_SIZE = 65536` (64 KiB, $2^{16}$ bytes)
- `MIN_CHUNK_SIZE = 8192` (8 KiB)
- `MAX_CHUNK_SIZE = 131072` (128 KiB)
- `MASK = 0xFFFF000000000000` (16 leading one-bits)
- Update rule: `h = ((h << 1) + TABLE[b]) & 0xFFFFFFFFFFFFFFFF` using the exact 256-entry 64-bit table from `rust-gearhash` (Appendix B). Because the 1-bit shift + 64-bit wrap depends only on the most recent 64 bytes, implementations may skip updates for the first `MIN_CHUNK_SIZE - 64` bytes of each chunk.
- Empty files emit zero chunks and hash to `ZERO_HASH` (32 zero bytes). Non-empty files smaller than 8 KiB produce a single chunk.

### Domain-Separated Keyed BLAKE3 Hashing

All hashes are 32 bytes (256 bits) using BLAKE3 keyed mode:

| Hash Type              | Key Name                                                 | Domain / Input                                                           |
| ---------------------- | -------------------------------------------------------- | ------------------------------------------------------------------------ |
| Chunk Hash             | `DATA_KEY` (`0x66, 0x97, 0xf5, ... 0xf2, 0x29`)          | Raw chunk bytes                                                          |
| Internal Node Hash     | `INTERNAL_NODE_KEY` (`0x01, 0x7e, 0xc5, ... 0x71, 0x3f`) | Concatenated UTF-8 lines `{hash_hex} : {size}\n`                         |
| File Hash              | `ZERO_KEY` (32 zero bytes)                               | Final keyed hash over Merkle root (`ZERO_HASH` directly for empty files) |
| Term Verification Hash | `VERIFICATION_KEY` (`0x7f, 0x18, 0x57, ... 0x94, 0xc3`)  | Raw 32-byte concatenation of chunk hashes in `[start_index, end_index)`  |

- **Non-binary Merkle tree:** XET does _not_ use a standard binary Merkle tree. `MEAN_BRANCHING_FACTOR = 4`, `MAX_CHILDREN = 9`, cutting once at least 3 children are accumulated and `u64_le(h[24:32]) % 4 == 0` (or at 9 children / end of list).
- **Quirky hex byte order (interoperability trap):** XET string hashes split the 32-byte digest into four 8-byte segments, interpret each as a little-endian `u64`, and format as 16 lowercase hex chars (e.g., raw `[0x00..0x1f]` becomes `07060504030201000f0e0d0c0b0a090817161514131211101f1e1d1c1b1a1918`). Even `FileMetadataExt`'s SHA-256 field stores bytes in this internal order rather than raw big-endian digest order.

### Xorb Container Format

- **Limits:** `MAX_XORB_SIZE = 67108864` (64 MiB uncompressed payload sum) and `MAX_XORB_CHUNKS = 8192` (typical target: ~1,024 chunks).
- **Chunk header (8 bytes):** version (`1 B`, must be `0`), compressed size (`3 B` LE, must be `<= min(256 KiB, remaining)`), compression type (`1 B`), uncompressed size (`3 B` LE, must be `<= 128 KiB`).
- **Compression types:** `0` = `None`, `1` = `LZ4` (Frame format, not raw block format), `2` = `ByteGrouping4LZ4` (4-byte lane transpose before LZ4 Frame—targets `float32`/`float16` tensors and structured numeric arrays).
- **Footer (`CasObjectInfo`):** magic idents `XETBLOB` (v1), `XBLBHSH` (v0), `XBLBBND` (v1), plus trailer and 4-byte LE `info_length`. Clients SHOULD omit the footer on upload; servers reconstruct and append it before storage.

### Shard Metadata Format

- **Header (48 bytes):** 32-byte magic tag (`14 B` ASCII app ID + `0x00` + fixed 17-byte `SHARD_MAGIC_SEQUENCE`; Hugging Face uses `HFRepoMetaData`), `8 B` version (`2`), `8 B` footer size (`0` when omitted on upload).
- **Sections:** File Info (`FileDataSequenceHeader`/`Entry`, optional `WITH_VERIFICATION` and `WITH_METADATA_EXT`, 48-byte bookend), CAS Info (`CASChunkSequenceHeader`/`Entry`, `GLOBAL_DEDUP_ELIGIBLE` flag, 48-byte bookend), optional sorted 64-bit truncated-hash Lookup Tables (File/CAS `12 B`, Chunk `16 B`), and 200-byte Footer (including `chunk_hash_key`, `shard_key_expiry`, and byte-accounting fields).

## Global Deduplication, Privacy, and CDN Caching

- **Deduplication eligibility:** A chunk is queried globally only if it is (1) the first chunk of a file, (2) flagged `GLOBAL_DEDUP_ELIGIBLE`, or (3) `u64_le(h[24:32]) % 1024 == 0`.
- **Keyed-hash anti-enumeration:** Global dedup shard responses mask returned chunk hashes via `blake3_keyed_hash(footer.chunk_hash_key, chunk_hash)`. Clients can only match chunks they already possess, and `chunk_hash_key` rotates with `shard_key_expiry`. However, the HTTP `200`/`404` status of `GET /v1/chunks/{namespace}/{chunk_hash}` still reveals chunk existence across the index unless sensitive content opts out of global dedup.
- **Fragmentation prevention:** Implementations should require minimum contiguous runs (e.g., 8 chunks or 1 MiB) before referencing deduplicated chunks to avoid scattering reads across too many xorbs.
- **Two CDN authorization patterns:**
  1. _Edge-Authenticated URLs:_ Path contains only the xorb hash; edge auth validates signed cookies/tokens per request. Cache key is `(xorb_hash, Range)` only—maximizing shared CDN hit rate for gated artifacts.
  2. _Query-Signed URLs:_ Pre-signed cloud URLs with query parameters; cache key must include all signature parameters, lowering hit rate unless excluded from CDN caching.
- **HTTP cache headers:** Xorbs use `Cache-Control: public, immutable, max-age=<url_ttl_seconds>` (bounded by pre-signed URL expiry) with `ETag: "<xorb_hash>"` (semantic ETag, not serialized byte identity). Reconstruction responses use `Cache-Control: private, no-store`. Dedup responses use `Cache-Control: private, max-age=3600` + `Vary: Authorization`.

## Design Trade-Offs, Failure Modes & Comparison

| Dimension           | XET (`draft-denis-xet-06`)                                                                               | `iroh-blobs` / `bao-tree`                                       | Nix NAR / Static HTTP                        |
| ------------------- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- | -------------------------------------------- |
| Primary Goal        | Cross-file CDC deduplication + range reconstruction over HTTP/CDN                                        | Verified P2P streaming of whole blobs over QUIC                 | Deterministic whole-archive closure delivery |
| Hashing             | Keyed BLAKE3, variable 3–9 fan-out Merkle tree, LE-u64 hex                                               | BLAKE3 binary Bao tree (outboard/inboard)                       | SHA-256 flat file hash                       |
| Chunking            | Variable Gearhash CDC (8–128 KiB, 64 KiB target)                                                         | Fixed 1 KiB–16 KiB Bao leaf/chunk groups                        | Whole-NAR (no sub-file dedup)                |
| Transport / Caching | HTTP `Range` + `206 Partial Content` + S3/R2/CDN                                                         | QUIC ALPN P2P + relay fallback                                  | HTTP/3 static object store                   |
| Suite Agility       | Out-of-band server config (no suite ID in binary headers)                                                | Fixed BLAKE3 Bao format                                         | Hash prefix in SRI / Nix store path          |
| Key Risk / Trap     | Non-standard LE-u64 hex order; unauthenticated dedup `200`/`404` oracle; I-D has no IETF formal standing | Whole-blob focus (cross-file dedup needs higher-layer chunking) | Poor delta reuse across small rebuilds       |

**Notable specification caveats (verified directly in `draft-denis-xet-06`):**

- Binary headers (`xorb` and `shard`) carry **no algorithm-suite identifier**; suite agreement is purely out-of-band.
- Range queries use exclusive `[start, end)` for chunk indices but **inclusive** byte ranges for HTTP `url_range`—an easy off-by-one bug source for custom clients.
- `draft-denis-xet-06` is an individual Informational draft (`Expires: 17 June 2027`) with no IANA registrations and no RFC stream consensus yet.

## Relevance to `developing-today/code`

- **Cloudflare / Nix binary cache & `fleet` artifact distribution:** For large Nix store paths, OCI images, and ML weights served from Cloudflare R2, XET's **edge-authenticated CDN pattern** (`(xorb_hash, Range)` cache key behind per-request Worker token validation) pairs directly with immutable content addressing and avoids per-user query-signature cache fragmentation.
- **`id` / `iroh-blobs` hybrid:** Do _not_ replace `bao-tree` for P2P verified streaming inside `id`. Instead, evaluate XET's **Gearhash CDC + `ByteGrouping4LZ4` + fragment-avoidance run threshold (≥ 8 chunks / 1 MiB)** if `id` or `launchpad` later adds multi-version large-binary/model/cartridge sync across HTTP mirrors.
- **Cross-platform / Wasm / Android:** Both BLAKE3 (Wasm SIMD + NEON) and LZ4 Frame have mature pure-Rust and Wasm builds; Gearhash is a tiny 2 KiB lookup table with trivial 64-bit wrapping arithmetic suitable for browser Workers, Android, and edge runtimes without heavy C dependencies.
- **Security boundary:** If adopting XET-style global dedup for multi-tenant `fleet` or `super` buckets, isolate deduplication namespaces per trust boundary to prevent cross-tenant existence-oracle leaks via `200`/`404` responses.

## Primary Sources

- [IETF Internet-Draft `draft-denis-xet-06` (Dec 14, 2026)](https://datatracker.ietf.org/doc/draft-denis-xet/)
- Reference spec repository: `https://github.com/jedisct1/draft-denis-xet`
- Reference test vectors dataset: `https://huggingface.co/datasets/xet-team/xet-spec-reference-files`
- Referenced RFCs/specs inside `draft-denis-xet-06`: [BLAKE3 spec](https://github.com/BLAKE3-team/BLAKE3-specs/blob/master/blake3.pdf), [LZ4 Frame format](https://github.com/lz4/lz4/blob/dev/doc/lz4_Frame_format.md), [FastCDC (USENIX ATC 2016)](https://www.usenix.org/conference/atc16/technical-sessions/presentation/xia), [`rust-gearhash`](https://github.com/srijs/rust-gearhash)
