# Nostr Blossom (`BUD-00`–`BUD-13`, 2025–2026): SHA-256 Content-Addressed HTTP Blob Storage, `kind:24242` BIP-340 Auth, Cloudflare R2 CDNs & `blossom-rs` vs. `iroh-blobs`/BLAKE3 & Pubky

- **Category**: Decentralization & Protocols — Content-Addressed HTTP Blob Storage & Sovereign Media Delivery
- **Catalog Track**: Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
- **Last Verified**: 2026-12-27
- **Primary Subjects**: Blossom Specification (`hzrd149/blossom`, `BUD-00`–`BUD-13`, Public Domain), `hzrd149/blossom-server` (Deno 2 / Hono / LibSQL), `blossom-rs` (`v0.6.1`), Cloudflare R2 + Blossom CDN hybrids
- **Comparison Baselines**: `iroh-blobs` `0.90`–`1.0` + BLAKE3 `bao-tree`, Pubky Homeserver `0.2.0`, IPFS Kubo, UCAN `1.0`, `id` & `Launchpad`

## Executive Summary

**Blossom** (`hzrd149/blossom`, public domain) is a minimalist, HTTP-native specification for storing and retrieving **SHA-256 content-addressed binary blobs** across untrusted public servers using **Nostr BIP-340 public-key identities** ([hzrd149/blossom](https://github.com/hzrd149/blossom)). Rather than building a custom P2P DHT or QUIC transport, Blossom decouples _blob identity_ (`/<sha256>[.ext]`) from _host location_ via user-signed server lists (`kind:10063`, `BUD-03`), allowing browsers, CDNs (such as Cloudflare R2), and standard HTTP caches to serve immutable media and encrypted chunks while letting clients fail over cleanly across mirrors if any single host disappears.

Between 2025 and late 2026, the Blossom specification expanded from its original media-upload core (`BUD-01`–`BUD-06`) to **`BUD-13`**, adding **path-based uploads (`PUT /<sha256>`, `BUD-13`)**, **dedicated Nostr auth (`BUD-11`, `kind:24242`)**, **separated blob management (`BUD-12`)**, **Blossom URIs (`BUD-10`)**, and **abuse reporting (`BUD-09`)**, while explicitly marking two early endpoints—**server-side `PUT /mirror` (`BUD-04`)** and **public `GET /list/<pubkey>` (`BUD-12`)**—as **unrecommended** due to SSRF/abuse and metadata-enumeration risks ([hzrd149/blossom](https://github.com/hzrd149/blossom); [hzrd149/blossom-server](https://github.com/hzrd149/blossom-server/blob/master/README.md); [johninnis/nostr-blossom](https://github.com/johninnis/nostr-blossom)).

For **`id`** and **`Launchpad`**, Blossom is **not** a replacement for **`iroh-blobs` + BLAKE3 (`bao-tree`)** on large, resumable, incrementally verified P2P streams (because flat SHA-256 cannot verify partial byte ranges without an external chunk tree such as `hashtree`). **However**, Blossom's dead-simple HTTP `GET /<hash>` + preflight `HEAD /upload` + R2-backed mirror-list pattern is an ideal blueprint for **`Launchpad`** and **`id`**'s public-edge fallback CDN layer (browser-native media, static Wasm/cartridge assets, and encrypted chunk stores backed by Cloudflare R2).

## 1. Specification Architecture (`BUD-00` through `BUD-13`)

| BUD        | Title / Mechanism                    | Endpoints / Event Kinds                       | Status & Operational Notes (2026)                                                                                                                                                                                                     |
| ---------- | ------------------------------------ | --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **BUD-01** | Server Requirements & Blob Retrieval | `GET /<sha256>[.ext]`, `HEAD /<sha256>[.ext]` | Core read surface; public by hash, trivial CDN/browser caching ([hzrd149/blossom](https://github.com/hzrd149/blossom)).                                                                                                               |
| **BUD-02** | Blob Upload                          | `PUT /upload`                                 | Content-addressed upload; `DELETE` and `GET /list` refactored into `BUD-12` ([johninnis/nostr-blossom](https://github.com/johninnis/nostr-blossom)).                                                                                  |
| **BUD-03** | User Server List                     | Nostr `kind:10063`                            | Publishes a user's ordered list of Blossom servers for host-independent hash resolution.                                                                                                                                              |
| **BUD-04** | Mirroring Blobs                      | `PUT /mirror`                                 | **Marked unrecommended upstream** (server-side fetch SSRF/bandwidth-amplification surface).                                                                                                                                           |
| **BUD-05** | Media Optimization                   | `HEAD /media`, `PUT /media`                   | Optional transcoding (`ffmpeg` for video); `blossom-server` defaults `media.requirePubkeyInRule: true` to prevent unauthenticated CPU DoS ([blossom-server README](https://github.com/hzrd149/blossom-server/blob/master/README.md)). |
| **BUD-06** | Upload Preflight                     | `HEAD /upload`                                | Checks `X-Content-Length`, `X-Content-Type`, `X-SHA-256` before streaming payload bytes.                                                                                                                                              |
| **BUD-07** | Payment Required                     | HTTP `402`                                    | Payment-gated storage quotas / paid uploads.                                                                                                                                                                                          |
| **BUD-08** | Nostr File Metadata Tags             | `nip94` descriptor field                      | Embeds NIP-94 file metadata in blob descriptor responses.                                                                                                                                                                             |
| **BUD-09** | Blob Report                          | `PUT /report`                                 | Accepts NIP-56 `kind:1984` abuse reports for operator moderation.                                                                                                                                                                     |
| **BUD-10** | Blossom URI Schema                   | `blossom:<sha256>...`                         | Standardized host-agnostic URI format with optional server hints.                                                                                                                                                                     |
| **BUD-11** | Nostr Authorization                  | Nostr `kind:24242`                            | BIP-340 Schnorr-signed ephemeral auth tokens scoped to action/hash/expiration.                                                                                                                                                        |
| **BUD-12** | Blob Management                      | `DELETE /<sha256>`, `GET /list/<pubkey>`      | `GET /list/<pubkey>` is **marked unrecommended** and disabled by default (`list.enabled: false`) in `blossom-server` to curb user-blob enumeration.                                                                                   |
| **BUD-13** | Path-Based Blob Upload               | `PUT /<sha256>`, `POST /<sha256>`             | Aligns upload URLs directly with content-addressed paths (with optional mirroring on `POST`).                                                                                                                                         |

## 2. Ecosystem Implementations & Cloudflare R2 Patterns (2025–2026)

1. **Reference `hzrd149/blossom-server` (Deno 2 / Hono / LibSQL)**:
   - Ships hardened defaults: pubkey allow-list storage rules (`requirePubkeyInRule: true` for both uploads and `BUD-05` media transcoding), `list.enabled: false`, configurable `mirror.connectTimeout` (30s default), and Nostr auth required for deletes ([blossom-server README](https://github.com/hzrd149/blossom-server/blob/master/README.md)).
2. **Rust `blossom-rs` (`v0.6.1`)**:
   - Embeddable Rust Blossom server + async client with BIP-340 Nostr auth (`BUD-01`+), suitable for embedding into Rust services or `id`/`Fleet` edge gateways ([Lib.rs Cryptography](https://lib.rs/cryptography)).
3. **Cloudflare R2 + Encrypted Chunk Trees (`hashtree` / Workers)**:
   - Production deployments pair Blossom servers with **Cloudflare R2** object storage and CDN caching (e.g., `hashtree.iris.to` storing content-hash-key encrypted file chunks backed by `cdn.iris.to` on R2, and Worker/R2 `BUD-01`/`02` projections such as Kotoba) ([Sirius Nostr Post, Nov 2026](https://nostr.com/nprofile1qqsy2ga7trfetvd3j65m3jptqw9k39wtq2mg85xz2w542p5dhg06e5qpqq2yfcsn); [Kotoba Libraries, Dec 2026](https://kotoba-lang.org/libraries/)).
   - **Why Chunking Matters**: Because Blossom addresses whole blobs by flat **SHA-256**, large files cannot be incrementally verified during streaming unless the client splits them into encrypted/content-addressed chunks (e.g., a Merkle/hashtree manifest stored as its own Blossom blob).

## 3. Security & Failure Modes

- **SSRF & Bandwidth Abuse on `PUT /mirror` (`BUD-04`)**: Allowing arbitrary servers to fetch user-supplied origin URLs recreates classic SSRF and outbound-bandwidth abuse; upstream now marks `BUD-04` unrecommended. Any operator enabling mirroring must enforce strict egress IP filtering (blocking RFC1918, loopback, link-local metadata) and size/timeout caps.
- **No Verified Range Streaming**: Unlike BLAKE3/Bao (`iroh-blobs`), a client issuing an HTTP `Range` request against a flat SHA-256 Blossom blob cannot cryptographically verify the slice until the entire file is downloaded.
- **Public-Read Default & Privacy**: `BUD-01` reads are unauthenticated by design (`GET /<sha256>`). Private blobs _must_ be client-side encrypted (e.g., convergent/content-hash-key or per-group MLS/NIP-44 keys) before upload, and `GET /list/<pubkey>` should stay disabled to prevent cross-blob correlation.

## 4. Comparative Matrix: Blossom vs. `iroh-blobs`, Pubky & IPFS Kubo

| Dimension                           | Nostr Blossom (`BUD-01`–`13`)                                 | `iroh-blobs` `1.0` + BLAKE3                        | Pubky Homeserver `0.2.0`               | IPFS Kubo                         |
| ----------------------------------- | ------------------------------------------------------------- | -------------------------------------------------- | -------------------------------------- | --------------------------------- |
| **Addressing / Hash**               | Flat **SHA-256** (`/<sha256>`)                                | **BLAKE3** + `bao-tree` Merkle slices              | Public-key path (`pubky://<pk>/path`)  | Multihash CID (DAG-PB / UnixFS)   |
| **Verified Streaming**              | **No** (whole-blob verify unless client chunks)               | **Yes** (native 16 KiB Bao verified streaming)     | Whole-object / HTTP                    | Block-level (UnixFS DAG)          |
| **Transport & CDN Fit**             | **Plain HTTP/1.1–3** (native Cloudflare R2 / browser `<img>`) | QUIC P2P + relays (needs gateway for plain HTTP)   | HTTP + Pkarr/Mainline DHT              | libp2p Bitswap + HTTP/SW gateways |
| **Auth / Capabilities**             | Nostr `kind:24242` BIP-340 signed events                      | NodeId / ticket / application-layer ACL            | Grant PoP auth / Pkarr                 | Open / pinning service API keys   |
| **Best Fit for `id` & `Launchpad`** | **R2-backed public CDN / encrypted chunk mirror fallback**    | **Primary P2P sync & verified artifact streaming** | Credible-exit mutable user homeservers | Legacy IPFS gateway interop only  |

Cross-references in this catalog:

- Nostr & Capabilities: [Nostr NIP-44, NIP-59 & Marmot MLS](./nostr-nip44-nip59-and-marmot-mls-2025-2026-mdk-audit-dual-layer-exporter-secret-encryption-and-decentralized-commit-races-2026.md) and [UCAN 1.0 Delegation & Invocation](./ucan-10-delegation-and-invocation-2025-2026-dag-cbor-varsig-policy-attenuation-and-offline-capabilities-2026.md).
- Content-Addressed P2P & Verified Streaming: [Iroh 1.0 & `iroh-blobs` 0.90–1.0](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md), [BLAKE3 1.8.0–1.8.9 & `bao-tree`](./blake3-180-to-189-and-bao-tree-2025-2026-hazmat-api-wasm-simd-supply-chain-and-avx512-hardening-2026.md), [Pubky Homeserver 0.2.0 & Pkarr](./pubky-homeserver-020-and-sdk-2026-pkarr-mainline-dht-grant-pop-auth-guarded-storage-and-credible-exit-vs-iroh-willow-and-atproto-2026.md), and [IPFS Kubo Optimistic Provide vs. `iroh-blobs`](./starter-ipfs-kubo-optimistic-provide-and-service-worker-gateways-vs-iroh-blobs-2026.md).

## 5. Concrete Takeaways for `id` & `Launchpad`

1. **Keep `iroh-blobs` + BLAKE3 as the Primary Sync Plane, Borrow Blossom's HTTP Contract for R2 Edge Fallback**:
   - Exposing content-addressed immutable blobs over plain `GET /<hash>` + `HEAD /upload` preflight (`BUD-06`) backed by **Cloudflare R2** gives browser clients zero-friction CDN caching and instant mirror failover without running a P2P stack in every browser tab.
2. **Enforce Blossom's 2026 Hardening Lessons Upfront**:
   - Never expose unauthenticated server-side `PUT /mirror` (`BUD-04`) or unauthenticated `GET /list/<pubkey>` (`BUD-12`) on any `id`/`Launchpad` blob gateway; require pre-upload client-side chunk encryption for private payloads and explicit pubkey/capability checks on all mutating or CPU-intensive endpoints.

## Sources

- [GitHub — `hzrd149/blossom` (BUD-00 through BUD-13 Specification, Public Domain)](https://github.com/hzrd149/blossom)
- [GitHub — `hzrd149/blossom-server` README (Deno 2 / Hono / LibSQL Reference Server & Hardened Defaults)](https://github.com/hzrd149/blossom-server/blob/master/README.md)
- [GitHub — `johninnis/nostr-blossom` (BUD-02 to BUD-12 Refactor Notes)](https://github.com/johninnis/nostr-blossom)
- [Lib.rs Cryptography — `blossom-rs` v0.6.1 (Rust Embeddable Blossom Server & BIP-340 Auth)](https://lib.rs/cryptography)
- [Kotoba Libraries — Cloudflare R2 Worker Blossom (`BUD-01`/`02`) Projection (Dec 12, 2026)](https://kotoba-lang.org/libraries/)
- [Nostr / Sirius — Content-Hash-Key Encrypted `hashtree.iris.to` Blossom + Cloudflare R2 CDN Pattern (Nov 2, 2026)](https://nostr.com/nprofile1qqsy2ga7trfetvd3j65m3jptqw9k39wtq2mg85xz2w542p5dhg06e5qpqq2yfcsn)
