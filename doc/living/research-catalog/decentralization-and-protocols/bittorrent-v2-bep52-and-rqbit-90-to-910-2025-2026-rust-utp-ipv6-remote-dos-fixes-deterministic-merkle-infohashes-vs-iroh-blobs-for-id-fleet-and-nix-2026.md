# BitTorrent v2 (`BEP 52`) & `rqbit`/`librqbit` 9.0–9.1.0 (2025–2026): Rust uTP/IPv6 Engine, Remote-DoS Hardening, Deterministic Merkle Infohashes & Comparison with `iroh-blobs`

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Status**: Researched (2026-12-26)
- **Refs**: `#20785`
- **Applies To**: `id`, `fleet`, `launchpad`, Nix binary cache / open-weight model & large public artifact distribution, `iroh-blobs` / BLAKE3+Bao transport boundary

## 1. Executive Summary

While `iroh-blobs` (BLAKE3 + Bao over QUIC) is our primary verified-streaming layer for authenticated peer-to-peer sync in `id` and `fleet`, **BitTorrent v2 (`BEP 52`)** and pure-Rust engines led by **[`ikatson/rqbit`](https://github.com/ikatson/rqbit) (`librqbit` `9.0.0` → `9.1.0`, October 29, 2026)** remain uniquely relevant whenever multi-gigabyte **public** artifacts (open-weight AI models, Nix store snapshots, or large public game/asset packs) need untrusted public swarm offloading rather than paying Cloudflare R2 or GCP egress.

Across 2025–2026, two developments reshaped the Rust BitTorrent landscape:

1. **`rqbit` / `librqbit` `9.0`–`9.1.0`** migrated to Rust 2024, added optional **uTP** transport (`#322`), **default dualstack IPv6 + IPv4** (including pure-IPv6), stateless `rqbit download` CLI instances, HTTP API torrent creation (`#387`), and critical **remote-DoS crash fixes in `9.1.0` (October 29, 2026)** stopping remote peers from crashing clients via deeply nested bencode (`#660`), an off-by-one `ut_metadata` bounds check (`#704`), or listener accept panics (`#674`) ([rqbit Releases](https://github.com/ikatson/rqbit/releases); [librqbit on Lib.rs](https://lib.rs/crates/librqbit); [librqbit-core 9.1.0 on Docs.rs](https://docs.rs/crate/librqbit-core/latest)).
2. **BitTorrent v2 (`BEP 52`)** — featuring per-file **SHA-256 Merkle trees** over **16 KiB blocks**, block-level corruption attribution, cross-swarm file deduplication, and `btmh` (`0x12 0x20`) magnet multihashes — saw renewed focus in 2026 for reproducible open-weight model distribution ([Deterministic BitTorrent Infohashes for Open-weight Models, Dec 13, 2026](https://petronellatech.com/blog/deterministic-bittorrent-infohashes-for-open-weight-models/)), while `rqbit`'s own `BEP 52` support remains in staged multi-PR design ([ikatson/rqbit #546, Feb 2, 2026](https://github.com/ikatson/rqbit/issues/546)).

For `id` and `fleet`, **`iroh-blobs` stays the default for private/authenticated P2P sync and NAT-traversed mobile/Wasm apps**, while **`librqbit` (`9.1.0+`)** is a clean embeddable Rust option strictly for **public, read-only bulk artifact seeding/mirroring**—with hybrid `BEP 52` torrents pinned via deterministic infohash serialization rules once `rqbit #546` lands (or via `libtorrent 2.0` for v2-required swarms today).

## 2. BitTorrent v2 (`BEP 52`) Protocol Architecture & Deterministic Infohashes

Introduced in `libtorrent 2.0` (2020) and standardized in `BEP 52`, BitTorrent v2 modernizes v1's flat SHA-1 piece array into a content-addressed **SHA-256 Merkle tree per file** ([libtorrent Blog — BitTorrent v2](https://blog.libtorrent.org/2020/09/bittorrent-v2/)):

- **Per-File 16 KiB SHA-256 Merkle Trees**: Every non-empty file is split into **16 KiB blocks** hashed with SHA-256; leaf lists are padded to the next power of two and hashed pairwise to a 32-byte `pieces root` ([Deterministic BitTorrent Infohashes, Dec 13, 2026](https://petronellatech.com/blog/deterministic-bittorrent-infohashes-for-open-weight-models/)). Piece sizes must be a **power of two >= 16 KiB**, and every file is implicitly aligned to piece boundaries.
- **Immediate Block-Level Verification & Attribution**: Instead of downloading an entire multi-megabyte piece before discovering corruption (requiring v1 "smart-ban" heuristics), v2 validates each 16 KiB block against Merkle sibling hashes immediately—discarding only 16 KiB and identifying the malicious peer with certainty ([libtorrent Blog](https://blog.libtorrent.org/2020/09/bittorrent-v2/)).
- **Cross-Swarm File Deduplication & Compact Magnet Metadata**: Because each file's `pieces root` depends solely on its own bytes (not adjacent files), identical files can move across torrents without rehashing. The `info` dictionary uses a nested `file tree` map storing only root hashes, shrinking initial `ut_metadata` magnet downloads; piece-layer hashes are fetched on demand using **standard peer wire protocol message IDs `21` (hash request), `22` (hashes), and `23` (hash reject)** rather than BEP 10 extensions ([rqbit #546](https://github.com/ikatson/rqbit/issues/546)).
- **Hybrid Torrents (`btih` + `btmh`)**: A hybrid torrent includes both v1 SHA-1 `pieces` and v2 `file tree` (`meta version: 2`), producing a 20-byte SHA-1 `btih` and a 32-byte SHA-256 `btmh` (`0x12 0x20` multihash prefix) over the exact same bencoded `info` bytes—allowing simultaneous participation in v1 and v2 swarms (with DHT/tracker 20-byte truncation compatibility for v2) ([libtorrent Blog](https://blog.libtorrent.org/2020/09/bittorrent-v2/)).

### Failure Mode: Infohash Serialization Drift

As documented in December 2026 open-weight model packaging ([Deterministic BitTorrent Infohashes for Open-weight Models, Dec 13, 2026](https://petronellatech.com/blog/deterministic-bittorrent-infohashes-for-open-weight-models/)), any discrepancy in `info` dictionary construction splits a swarm completely because two different bencode byte sequences yield unrelated `btih`/`btmh` infohashes. Reproducible swarms require pinning:

- Layout mode (always multi-file hybrid `files` + `file tree`, even for single files),
- Exact `info.name` convention,
- Raw UTF-8 byte-order sorting per path component and lexicographic bencode dictionary keys,
- Strict integer encoding (no leading zeros) and deterministic padding rules (`.pad` files vs. unpadded single-file tails),
- Recording both `btih` and `btmh` in asset manifests.

## 3. `rqbit` & `librqbit` (`8.1.1` → `9.1.0`, 2025–2026) Architecture & Hardening

[`ikatson/rqbit`](https://github.com/ikatson/rqbit) is a pure-Rust, Tokio-based BitTorrent client and embeddable library (`librqbit`) with a REST HTTP API, streaming endpoints, Web UI, and Tauri desktop shell ([rqbit CLAUDE.md](https://github.com/ikatson/rqbit/blob/main/CLAUDE.md)).

### Modular Crate Architecture

- **`librqbit`**: High-level `Session` coordinator managing torrent lifecycles (`TorrentState`: initializing, live downloading/seeding, paused), pluggable `Storage` backends (`filesystem`, `mmap`, caching/timing middleware), and `http_api/` handlers.
- **`librqbit-core` (`9.1.0`)**: Core torrent metadata, `librqbit-bencode`, `librqbit-buffers`, and optional SHA-1 wrappers, built on **Rust 2024**, `tokio ^1`, `bytes ^1`, `parking_lot ^0.12`, `thiserror ^2`, and `tracing ^0.1` ([librqbit-core 9.1.0 Docs.rs](https://docs.rs/crate/librqbit-core/latest)).
- **Supporting protocol crates**: `dht` (BEP-5 Mainline DHT), `peer_binary_protocol`, `tracker_comms` (HTTP/UDP), and `upnp` ([rqbit CLAUDE.md](https://github.com/ikatson/rqbit/blob/main/CLAUDE.md)).

### 2025–2026 Release Progression & Security Fixes

| Release                          | Date                     | Verified Changes                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------- | ------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `8.1.1`                          | 2025-06-12               | Last `8.x` stable release ([Lib.rs](https://lib.rs/crates/librqbit)).                                                                                                                                                                                                                                                                                           |
| `9.0.0-beta.0` / `beta.1`        | 2025-06-15               | Added **uTP support** (disabled by default, `#322`), **full dualstack IPv6 + IPv4** by default (plus pure-IPv6), stateless `rqbit download` CLI (independent ports from `rqbit server`), HTTP API torrent creation (`#387`), and `backoff` -> `backon` (`#378`) ([rqbit Releases](https://github.com/ikatson/rqbit/releases)).                                  |
| `9.0.0-rc.0` → `9.0.0` / `9.0.1` | 2026-06-03 to 2026-08-20 | Refactored compact WebUI/desktop layout, configurable `DhtConfig::listen_addr` (`#591`), and pre-9 stabilization (`#604`) ([rqbit Releases](https://github.com/ikatson/rqbit/releases); [Docs.rs](https://docs.rs/crate/librqbit-core/latest)).                                                                                                                 |
| `9.1.0`                          | 2026-10-29               | **Critical remote-DoS security & stability fixes**: bounded bencode deserializer recursion depth to stop remote stack-overflow aborts (`#660`), fixed off-by-one `ut_metadata` bounds check preventing remote panic (`#704`), and stopped panics in incoming-connection listener accept (`#674`) ([rqbit Releases](https://github.com/ikatson/rqbit/releases)). |

### `BEP 52` Implementation Status in `rqbit` (`#546`)

Full `BEP 52` support in `rqbit` is tracked in [Issue #546 (Feb 2, 2026)](https://github.com/ikatson/rqbit/issues/546) as a 4-phase, ~16-PR stacked design:

1. **Core Types & Parsing**: `V2FileTreeNode`/`V2FileEntry`, `Option` on v1 `pieces`, strict `file tree` validation (root must be directory, path-traversal prevention for `../`, `./`, and path separators, raw byte-string key ordering).
2. **Merkle Tree Verification**: `merkle.rs` in `librqbit-core` with `PieceVerifier` (`V1`/`V2`/`Hybrid`).
3. **Peer Protocol Upgrade**: Handshake v2 bit + standard wire messages `21`/`22`/`23`.
4. **Dual-Pipeline Torrent Creation**: Parallel SHA-1 + SHA-256 creation with file-aligned v2 pieces.

Until `#546` merges, `rqbit` is **v1-only** in production; callers requiring strict `BEP 52` / hybrid swarms today must use `libtorrent 2.0`-based tooling (e.g., qBittorrent / `libtorrent-rasterbar`).

## 4. Comparison: BitTorrent v2 (`BEP 52` / `rqbit`) vs. `iroh-blobs` (`BLAKE3` / `Bao`)

| Dimension                 | BitTorrent v2 (`BEP 52`) + `librqbit 9.1.0`                                                            | `iroh-blobs` (`BLAKE3` + `Bao` over QUIC)                                                                             |
| ------------------------- | ------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------- |
| Hash & Merkle structure   | SHA-256 16 KiB Merkle tree per file (`btmh`); v1 SHA-1 in `rqbit 9.1.0` until `#546`                   | BLAKE3 1 KiB chunk / 16 KiB chunk-group Bao outboard verified streaming                                               |
| Transport & NAT traversal | TCP + optional uTP (UDP) + UPnP + BEP-5 DHT; weak symmetric-NAT traversal                              | QUIC (`noq`) with QNT holepunching + self-hosted relays + PQ TLS (`X25519MLKEM768` in `iroh 1.5–1.7`)                 |
| Access control & privacy  | Public swarms by default; IP addresses exposed to swarm peers/DHT                                      | Authenticated peer/relay paths, hash-based capability/ACL gating, private cluster meshes                              |
| Browser / Wasm / Android  | Native Rust (`librqbit`) embeds cleanly on Linux/macOS/Windows/Android, **not** browsers (raw TCP/UDP) | First-class Rust, UniFFI Android/Swift, and browser WebAssembly via relay/WebTransport roadmap                        |
| Primary sweet spot        | Public bulk mirroring (open-weight models, ISOs, public Nix/dataset mirrors) to cut CDN egress         | Authenticated `id` / `fleet` sync, mobile/NAT-traversed P2P, and verified Nix/artifact delivery inside private meshes |

## 5. Concrete Relevance to `id`, `fleet`, `launchpad` & Nix

1. **Keep `iroh-blobs` as Primary for `id` & `fleet`**: `iroh-blobs` wins decisively on NAT traversal, post-quantum transport encryption (`X25519MLKEM768`), BLAKE3 throughput, and private peer topologies. Do not replace `iroh-blobs` with BitTorrent for private user or node sync.
2. **Use `librqbit 9.1.0+` Strictly as an Optional Public Swarm Offload**: If `launchpad` or homelab/Nix infrastructure distributes multi-GB public artifacts (open-weight LLM weights, NixOS images, or public ROC Arcade asset packs), `librqbit` provides a zero-C++ Rust library with HTTP streaming and dualstack IPv6—**pinning `>= 9.1.0`** to pick up the October 2026 remote-DoS fixes (`#660`, `#704`, `#674`).
3. **Require Deterministic Hybrid Infohashes for Public Mirrors**: Whenever publishing public torrents, pin exact `info`-dictionary serialization (UTF-8 path sort, fixed keys, dual `btih`/`btmh` inventory) and watch `ikatson/rqbit#546` before enabling v2-only swarms in pure-Rust seeders.
4. **Parser Fuzzing Takeaway for `id`**: `rqbit 9.1.0`'s remote bencode stack-overflow (`#660`) and `ut_metadata` off-by-one (`#704`) mirror classic untrusted-peer parser bugs; enforce explicit recursion depth and bounds limits on every untrusted wire decoder in `id` (CBOR, bencode, or custom RPC frames).

## 6. Cross-References in `doc/living/research-catalog/decentralization-and-protocols/`

- [iroh 1.0 & iroh-blobs 0.90–1.0: irpc, Connection Pool & Modular Protocols (2026)](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [iroh 1.5–1.7: Post-Quantum X25519MLKEM768, Relay v3 & noq Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [iroh pkarr Mainline DHT Node & Content Discovery Privacy Limits (2026)](./iroh-pkarr-mainline-dht-node-and-content-discovery-privacy-and-pq-limits-2026.md)
- [IPFS Kubo 0.39–0.43.1: Optimistic Provide, IPIP-0499 & Service Worker Gateways (2026)](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)
- [NATS 2.15 JetStream Object Store vs. iroh-blobs 0.105 Verified Streaming (2026)](./nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026.md)
- [Syncthing v2 (2025–2026): SQLite Backend, 3-Connection BEP & Rolling Hash Removal](./syncthing-v2-2025-2026-sqlite-backend-3-connection-bep-and-rolling-hash-removal-2026.md)
- [Starter: BLAKE3 1.8.9 Hazmat & Bao Tree Verified Streaming for id & Nix Cache (2026)](./starter-blake3-189-hazmat-and-bao-tree-verified-streaming-for-id-and-nix-cache-2026.md)

## 7. Primary Sources

- [ikatson/rqbit — Releases (`v9.0.0-beta.1` through `v9.1.0`, Oct 29, 2026)](https://github.com/ikatson/rqbit/releases)
- [ikatson/rqbit — Issue #546: BEP 52 (BitTorrent v2) Support Implementation Design (Feb 2, 2026)](https://github.com/ikatson/rqbit/issues/546)
- [ikatson/rqbit — Architecture & Crate Overview (`CLAUDE.md`)](https://github.com/ikatson/rqbit/blob/main/CLAUDE.md)
- [Lib.rs — `librqbit` Release History (`9.1.0`, Rust 2024)](https://lib.rs/crates/librqbit)
- [Docs.rs — `librqbit-core 9.1.0` Dependencies & Crate Metadata](https://docs.rs/crate/librqbit-core/latest)
- [libtorrent Blog — BitTorrent v2 (`BEP 52`) Technical Overview](https://blog.libtorrent.org/2020/09/bittorrent-v2/)
- [Petronella Tech — Deterministic BitTorrent Infohashes for Open-weight Models (Dec 13, 2026)](https://petronellatech.com/blog/deterministic-bittorrent-infohashes-for-open-weight-models/)
