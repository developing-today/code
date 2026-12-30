# Storj DCS (`v3.1`, July 2026 Pricing): 1D Reed-Solomon ($k=29, n=80$) Erasure Coding, AES-256-GCM & Macaroon Per-Grant Revocation, `storj/drpc` Satellites, and Comparison vs. Mysten Walrus RedStuff, `iroh-blobs` & Cloudflare R2 for `id`, `fleet` & `launchpad`

- **Category**: Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Last Verified**: 2026-12-30
- **Primary Sources**: [Storj Whitepaper v3.1 (Mar 2024)](https://static.storj.io/storjv3.pdf), [AIOZ Storage vs. Storj — Erasure Coding, Macaroons & July 2026 Pricing (Oct 28, 2026)](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/), [Cheap Object Storage 2026 — Storj vs. Cloudflare R2 & B2](https://hackceleration.com/labs/cheap/object-storage), [Cloudflare R2 vs. AWS S3 2026 — Zero Egress Math](https://klymentiev.com/blog/r2-vs-s3), [TrueNAS Forum — Storj July 2026 Pricing & Object Mount Minimums (Jun 2026)](https://forums.truenas.com/t/storj-price-increase-warning/66215), [Cowboy CIP-9 — Storj Macaroon & Satellite Coordination Trade-Offs (Nov 2026)](https://docs.cowboy.inc/cips/cip-9-runner-storage), [Storj S3 vs. MinIO AIStor Technical Comparison (Small-Object Splitting)](https://gist.github.com/harshavardhana/434226361f1d91061487e204617b5be8)
- **Related Catalog Entries**:
  - [Mysten Labs Walrus & RedStuff 2D Erasure Coding (2025–2026)](./mysten-walrus-redstuff-2d-erasure-coding-2025-2026-acds-async-storage-challenges-seal-encryption-sui-coordination-and-vs-iroh-blobs-blossom-r2-for-id-and-launchpad-2026.md)
  - [Iroh 1.0 & `iroh-blobs` 0.90–1.0](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
  - [Nostr Blossom BUD-01 to BUD-13](./nostr-blossom-bud01-to-bud13-2025-2026-sha256-http-blob-storage-kind24242-auth-r2-cdn-and-blossom-rs-vs-iroh-blobs-blake3-and-pubky-for-id-and-launchpad-2026.md)
  - [DASL STAR Streaming Archives vs. CARv1 & Bao-Tree](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md)
  - [BLAKE3 1.8.0–1.8.9 & `bao-tree`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md)
  - [Any-Sync & Any-Store (Anytype E2EE CRDT DAG over `drpc`/QUIC)](./any-sync-and-any-store-2025-2026-anytype-e2ee-crdt-dag-drpc-quic-acl-consensus-mit-vs-asal-boundary-and-vs-iroh-willow-automerge-for-id-2026.md)

## 1. Executive Summary & Architectural Thesis

**Storj DCS** (Decentralized Cloud Storage, whitepaper `v3.1`; expanded into GPU compute following its July 2024 acquisition of Valdi) is the longest-running production **1D Reed-Solomon erasure-coded** decentralized object store ([Storj v3.1 Whitepaper](https://static.storj.io/storjv3.pdf); [AIOZ vs. Storj, Oct 2026](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/)). Rather than relying on a blockchain consensus layer for metadata (like [Mysten Labs Walrus](./mysten-walrus-redstuff-2d-erasure-coding-2025-2026-acds-async-storage-challenges-seal-encryption-sui-coordination-and-vs-iroh-blobs-blossom-r2-for-id-and-launchpad-2026.md)) or full-replica mirroring, Storj pairs **client-side AES-256-GCM encryption**, **1D Reed-Solomon ($k = 29, n = 80$, ~2.76x expansion)** across globally distributed independent storage nodes, **Macaroon-based capability grants with per-grant child revocation**, and **centralized Satellite coordinators** speaking **`storj/drpc`** (an MIT-licensed lightweight drop-in replacement for gRPC).

On **July 1, 2026**, Storj transitioned projects to **Simplified Pricing** (**\$7/TB-month storage + \$7/TB egress**, with a **\$5/month flat minimum** on Standard/Advanced accounts, exempt when paying in USDC; higher \$50/month minimums apply to certain bundled Object Mount tiers) ([AIOZ vs. Storj, Oct 2026](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/); [TrueNAS Forum, Jun 2026](https://forums.truenas.com/t/storj-price-increase-warning/66215)). For `developing-today/code` (`id`, `fleet`, `launchpad`), that pricing shift draws a crisp architectural boundary: **Cloudflare R2** (\$15/TB-month, **\$0 egress**, 10 GB free tier) dominates hot/public/CDN delivery (`launchpad`, Nix binary caches, ROC Arcade assets) by **5x+**, while Storj remains competitive **only** for multi-terabyte cold/warm encrypted archival backups where monthly egress stays below ~1x stored volume and zero-knowledge client-side E2EE + Macaroon delegation are desired out of the box.

## 2. Core Protocol Architecture & Design Trade-Offs

1. **1D Reed-Solomon Erasure Coding ($k = 29, n = 80$)**:
   - Every encrypted object segment is split into **80 erasure-coded pieces** distributed across 80 distinct storage nodes, of which **any 29 pieces** suffice to reconstruct the segment ([AIOZ vs. Storj, Oct 2026](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/)).
   - **Storage vs. Repair Trade-Off**: At $80/29 \approx 2.76\times$ raw expansion, Storj achieves significantly lower raw storage overhead than Walrus's 2D RedStuff (~4.5x). However, because 1D Reed-Solomon lacks 2D cross-sliver recovery, **repairing lost pieces requires downloading at least 29 pieces (the full segment, $O(|\text{segment}|)$ bandwidth)** to a Satellite repair worker and re-uploading missing pieces—a constraint Storj's own whitepaper identifies as a primary limit on usable network capacity ([Storj v3.1 Whitepaper](https://static.storj.io/storjv3.pdf)).
   - **Small-Object Amplification**: Splitting a 1 KB unbatched object into `80 × (1 KB / 29 + Reed-Solomon parity overhead)` pieces plus Satellite metadata overhead causes severe small-file amplification ([Storj S3 vs. MinIO AIStor](https://gist.github.com/harshavardhana/434226361f1d91061487e204617b5be8)). Like Walrus, Storj strongly rewards packing small files into multi-megabyte archives (e.g., [DASL STAR](./dasl-star-streaming-archives-vs-carv1-and-bao-tree-verified-streaming-for-id-and-cloudflare-r2-2026.md) or Restic/Kopia packs).
2. **Client-Side AES-256-GCM & Macaroon Access Grants**:
   - Encryption keys derive from a client-held passphrase (AES-256-GCM); neither Satellites nor storage nodes hold plaintext keys.
   - Access delegation uses **Macaroon capability tokens** scoped by bucket, prefix, time window, and read/write/delete caveats. Unlike simpler DePIN designs (such as AIOZ Storage, which revokes an entire parent grant tree), Storj's revocation service supports **revoking a single child access grant** independently ([AIOZ vs. Storj, Oct 2026](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/)).
3. **Centralized Satellites & `storj/drpc` Transport**:
   - **Satellites** handle object metadata, node reputation/auditing, piece placement, repair orchestration, and billing. This eliminates blockchain latency and gas fees while providing S3-compatible gateways, but introduces a **semi-centralized control plane** (not permissionless like Sui/Walrus or fully peer-to-peer like `iroh-blobs`) ([Cowboy CIP-9, Nov 2026](https://docs.cowboy.inc/cips/cip-9-runner-storage)).
   - Storj's internal RPC stack, **`storj/drpc`** (MIT-licensed Go drop-in gRPC replacement), was engineered to cut HTTP/2 + gRPC overhead across high-fanout piece transfers—and has been independently adopted across the broader decentralized/dev-tool ecosystem, including [Anytype's `any-sync`](./any-sync-and-any-store-2025-2026-anytype-e2ee-crdt-dag-drpc-quic-acl-consensus-mit-vs-asal-boundary-and-vs-iroh-willow-automerge-for-id-2026.md) and Coder ([Coder Issue #20338](https://github.com/coder/coder/issues/20338)).

## 3. July 2026 Pricing & Economic Comparison vs. Cloudflare R2 and Backblaze B2

Using verified late-2026 list rates—Storj Simplified Pricing (**\$7/TB-mo storage, \$7/TB egress, \$5/mo minimum**; [AIOZ vs. Storj, Oct 2026](https://aiozstorage.network/knowledge-hub/detail/aioz-storage-vs-storj/)) vs. Cloudflare R2 (**\$15/TB-mo standard storage, \$0 egress, 10 GB free**; [R2 vs. S3 2026](https://klymentiev.com/blog/r2-vs-s3)) vs. Backblaze B2 (**\$6/TB-mo storage, egress free up to 3x storage**; [Cheap Object Storage 2026](https://hackceleration.com/labs/cheap/object-storage)):

| Monthly Workload | Storj (Jul 2026 Simplified) | Cloudflare R2 (Standard) | Backblaze B2 | Economic Winner |
| :--- | :--- | :--- | :--- | :--- |
| **Small Project** (200 GB stored, 300 GB egress) | **\$5.00** (hits \$5 floor) | **\$2.85** | **\$1.32** | Backblaze B2 / Cloudflare R2 |
| **Cold Backup** (1 TB stored, 0.1 TB egress) | **\$7.70** | **\$15.00** | **\$6.00** | Backblaze B2 / Storj |
| **Balanced** (1 TB stored, 1 TB egress) | **\$14.00** (\$7 + \$7) | **\$15.00** (\$15 + \$0) | **\$6.00** (under 3x free egress) | Backblaze B2 (Storj ~R2 parity) |
| **Hot / CDN / Nix Cache** (1 TB stored, 10 TB egress) | **\$77.00** (\$7 + \$70) | **\$15.00** (\$15 + \$0) | **\$76.00** (\$6 + \$70 overage) | **Cloudflare R2 (5.1x cheaper)** |

## 4. Architectural Comparison: Storj vs. Walrus RedStuff, `iroh-blobs` & Cloudflare R2

| Dimension | Storj DCS (`v3.1`) | Mysten Walrus (RedStuff) | `iroh-blobs` + `bao-tree` | Cloudflare R2 |
| :--- | :--- | :--- | :--- | :--- |
| **Erasure / Replication** | 1D Reed-Solomon ($k=29, n=80$, ~2.76x) | 2D Reed-Solomon (~4.5x) | 1x per pinning peer | Provider-managed (1x billed) |
| **Repair Bandwidth** | $O(|\text{segment}|)$ via Satellite | $O(|\text{blob}|/N)$ self-healing | Peer re-pinning | Internal to Cloudflare |
| **Control Plane** | Centralized Satellites (`storj/drpc`) | Sui blockchain + 2-week epochs | Decentralized (`iroh` NodeId) | Cloudflare global edge |
| **Encryption & AuthZ** | Built-in client AES-256-GCM + Macaroon per-grant revocation | Public by default; Seal Move policies | Capability tickets (`iroh`) | Bucket IAM / Workers AuthZ |
| **Small-Object Efficiency** | Poor (80-piece split amplification) | Poor (62.5 KiB metadata/node at $N=1{,}000$) | High (compact BLAKE3 hashes) | Medium (pack into STAR/CAR) |

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet`, `launchpad`)

1. **Keep Cloudflare R2 for `launchpad`, Nix Binary Cache & Public Assets**: Because Storj's July 2026 Simplified Pricing bills **\$7/TB egress** (and enforces a \$5/mo floor), any read-heavy workload (`launchpad` asset bundles, Nix cache NARs, ROC Arcade downloads) is **5x+ cheaper on Cloudflare R2** with zero egress fees.
2. **Consider Storj Only as an Optional Secondary Cold-Backup Target for `fleet`**: For multi-terabyte encrypted off-site homelab/cluster backups (Restic/Kopia packs with near-zero monthly reads), Storj's \$7/TB-mo storage + built-in client-side AES-256-GCM + S3 compatibility is viable—though Backblaze B2 (\$6/TB-mo with 3x free egress) undercuts it unless decentralized multi-operator physical diversity is explicitly required.
3. **Adopt Storj's Macaroon Per-Grant Revocation Pattern**: Storj's scoped capability grants with **independent single-child revocation** (without invalidating sibling or parent grants) is an excellent design reference for delegated storage/sync tokens in `id` and `fleet`—complementing [Eclipse Biscuit](../databases-authz-infra/) and `iroh` tickets.
4. **Verify 1D vs. 2D Erasure Coding Trade-Off for Self-Hosted `fleet` Archival**: Contrasting Storj ($80/29 \approx 2.76\times$ storage, $O(|\text{segment}|)$ repair) against Walrus RedStuff (~4.5x storage, $O(|\text{blob}|/N)$ repair) clarifies our `fleet` homelab design choice: for low-churn LAN clusters on fast local links, 1D Reed-Solomon saves ~40% disk space; for higher-churn WAN/edge clusters, 2D RedStuff avoids repair bandwidth storms.
