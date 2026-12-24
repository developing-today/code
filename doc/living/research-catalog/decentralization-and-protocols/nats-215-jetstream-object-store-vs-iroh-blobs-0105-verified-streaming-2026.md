# NATS 2.15 JetStream Object Store vs. `iroh-blobs` 0.105.0 Verified Streaming (2026)

- **Slug**: `nats-215-jetstream-object-store-vs-iroh-blobs-0105-verified-streaming-2026`
- **Category**: Distributed Object Replication, Content-Addressed Storage & Edge Sync
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [NATS Object Store vs. `iroh-blobs` 0.105 Artifact Sync for `fleet` and Nix Starter](./nats-object-store-vs-iroh-blobs-0105-artifact-sync-for-fleet-and-nix-starter.md)
  - [NATS Server 2.14–2.15 (2026 Refresh)](./nats-server-214-to-215-2026-refresh-fast-batch-publish-server-scheduling-leafnode-reload-safe-stream-moves-and-pq-mldsa-2026.md)
  - [Iroh 1.0 & `iroh-blobs` 0.90–1.0 Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Distributed systems in `developing-today/code` (`fleet`, `super`, `id`, and Cloudflare/Nix artifact caches) repeatedly face a binary-distribution choice: ship artifacts through **NATS JetStream Object Store** (current **NATS Server `2.15`**, released **2026-09-17**; `2.14` maintained, `2.13` skipped, `2.12` EOL `2026-08-12` at `v2.12.15`) ([NATS Release Notes](https://docs.nats.io/release-notes/), [NATS Object Store Docs](https://docs.nats.io/learn/object-store/)) or distribute them peer-to-peer with **`iroh-blobs` `0.105.0`** (released **2026-11-13**, built on `iroh 1.4.1` and `irpc 1.0`) ([n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs), [iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)). The two systems represent fundamentally different integrity and replication models: **name-addressed, cluster-replicated JetStream streams with whole-object SHA-256 verification on reassembly** versus **content-addressed, peer-to-peer QUIC transfers with incremental BLAKE3/Bao verified streaming and byte-range resumption**.

## 2. Architectural Comparison

| Dimension                          | NATS 2.15 JetStream Object Store                                                                                                                                                                                                                                           | `iroh-blobs` 0.105.0 (`iroh 1.4.1` / `irpc 1.0`)                                                                                                                                                                                 |
| ---------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Addressing Model**               | Mutable name-addressed buckets (`OBJ_<bucket>` JetStream stream); `ObjectInfo` metadata on `$O.<BUCKET>.M.<base64url(name)>`, chunks on `$O.<BUCKET>.C.>` ([Under the Hood](https://docs.nats.io/learn/object-store/under-the-hood))                                       | Immutable 32-byte **BLAKE3** content hashes (`Link`) + ordered **`HashSeq`** collections ([n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs))                                                                   |
| **Chunking & Wire Limits**         | Fixed chunks (**128 KB** default; must remain below server `max_payload`, default **1 MB**); `put` writes chunks first, then seals with `Nats-Rollup: sub` metadata ([Chunking](https://docs.nats.io/learn/object-store/chunking))                                         | Arbitrary byte-range requests over QUIC streams encoded as **BLAKE3/Bao** verified streams (16 KiB outboard chunk groups) ([BLAKE3 Hazmat API](https://www.iroh.computer/blog/blake3-hazmat-api))                                |
| **Integrity Verification**         | **Reassemble-then-verify**: client computes **SHA-256** (`SHA-256=<base64url(hash)>`) over all replayed chunks on `get`; corruption is only detected after full download                                                                                                   | **Incremental verified streaming**: every chunk is cryptographically verified against the root BLAKE3 hash as it arrives, enabling instant tamper rejection and partial resume ([Sendme](https://github.com/n0-computer/sendme)) |
| **Metadata, Watch & Deletion**     | `list` and `watch` subscribe only to `$O.<BUCKET>.M.>` (zero chunk bytes moved); soft-delete writes `Deleted=true` rollup marker and purges chunks; supports object links & headers ([Watching and Listing](https://docs.nats.io/learn/object-store/watching-and-listing)) | Blobs carry **no metadata**; higher layers use tags/temp-tags (`Stream` tag listings in `0.105.0`, `#344`) and `HashSeq` manifests; GC sweeps untagged blobs                                                                     |
| **Durability & Crash Safety**      | Raft-replicated JetStream file/memory storage (`AllowRollup: true`, `Discard: New`, `AllowDirect: true`)                                                                                                                                                                   | Local `redb 4.4.0` + filesystem store (`fs-store`); `0.105.0` added **`CrashConsistency::ProcessCrash`** (`#353`), **`PowerLoss`** data sync (`#352`), and breaking sync-before-complete on import (`#351`)                      |
| **Production Maturity (Dec 2026)** | **Production-ready** in NATS `2.15` (caveat: `nats.ws` `v1.30.3` / NBC `1.29.2` shipped a breaking migration for objects `>= 512 MB`) ([nats.ws Releases](https://github.com/nats-io/nats.ws/releases))                                                                    | **Pre-1.0 / Active Churn**: README explicitly warns `0.105.0` is _not yet considered production quality_ and points production users to `0.35` ([n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs))             |

## 3. Notable `iroh-blobs` 0.104–0.105 Hardening (Oct–Nov 2026)

Inspecting the primary `CHANGELOG.md` from `0.103.0` (June 2026) through `0.105.0` (Nov 13, 2026) reveals rapid maturation toward `1.0` ([iroh-blobs CHANGELOG.md](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)):

- **Crash Consistency & Durability (`0.105.0`)**: Fixed a critical durability gap by syncing imported blobs before marking them complete (`#351`), added OS crash detection/recovery (`CrashConsistency::ProcessCrash`, `#353`), and scoped file fsyncs cleanly to `CrashConsistency::PowerLoss` (`#352`).
- **GC Correctness (`0.104.1`)**: Eliminated a GC mark-phase TOCTOU race (`#248`), captured the protect set _after_ marking so live blobs are not swept (`#240`), and ensured `HashSeq` roots are traversed even when already live (`#317`).
- **Extensibility & Protocol Safety (`0.104.0`–`0.105.0`)**: Upgraded to **`irpc 1.0`** (`#335`) and **`iroh 1.4.1`** (`#318`), added `Store::from_client` for pluggable custom storage backends (`#259`), `Downloader::builder` custom ALPN support (`#283`), protocol state-machine checks (`proto::rules`, `#342`), non-canonical `RangeSpecSeq` rejection (`#309`), and non-blocking browser Wasm hashing (`#323`).

## 4. Failure Modes & Trade-Offs

- **NATS Object Store**: Not designed for untrusted P2P peers or partial-range streaming—an interrupted `put` can leave stale/failed chunks until purged, re-puts overwrite without version history (use NATS KV for revision history), and large `>= 512 MB` browser/WebSocket transfers hit `nats.ws` migration constraints.
- **`iroh-blobs`**: Requires explicit tag/temp-tag discipline (`temp_tag` for long downloads, `#236`) to prevent GC sweeps, carries breaking API churn across `0.10x` releases (`Store::from_client`, `EventMask` defaults, `irpc 1.0`), and lacks built-in mutable directory watches without pairing with `iroh-docs`, Willow, or NATS.

## 5. Concrete Relevance to `developing-today/code`

- **Split Control vs. Bulk Data Plane**: Use **NATS 2.15 JetStream Object Store** inside `fleet` and `super` for small-to-medium operational artifacts (configs, invoices, snapshots, `< 100 MB`) where Raft replication, `watch` notifications, and NATS account ACLs already exist.
- **Bulk Content-Addressed Sync (`id` & Nix Cache)**: Use **`iroh-blobs`** (tracking `0.105+` stabilization toward `1.0`) for multi-hundred-MB P2P asset sync, Nix NAR/chunk distribution, and offline-resumable transfers where incremental BLAKE3 verification and `Store::from_client` custom backends shine.
- **Cross-Platform / Wasm**: Both support browsers—NATS via `nats.ws` (WebSockets) and `iroh-blobs` via non-blocking Wasm hashing (`#323`) over WebTransport/relays—making a hybrid NATS-metadata + `iroh-blobs`-payload pattern viable across desktop, Android, and web.

## 6. Primary Citations

- [Find Release Information — NATS Documentation (`2.15` latest, `2.12` EOL)](https://docs.nats.io/release-notes/)
- [NATS Object Store Overview, Chunking, Under the Hood & Watching](https://docs.nats.io/learn/object-store/under-the-hood)
- [NATS Object Store Chunking & Integrity Verification](https://docs.nats.io/learn/object-store/chunking)
- [n0-computer/iroh-blobs Repository & README](https://github.com/n0-computer/iroh-blobs)
- [n0-computer/iroh-blobs CHANGELOG.md (`0.103.0`–`0.105.0`)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [nats-io/nats.ws Releases (`v1.30.3` / 512 MB Object Store note)](https://github.com/nats-io/nats.ws/releases)
