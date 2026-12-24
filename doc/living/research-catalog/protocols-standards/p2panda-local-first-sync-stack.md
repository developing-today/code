# p2panda (`0.7.x`) Modular Local-First P2P Sync Stack

- **Status:** `Deep Research Complete`
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#13926`, `#27665`, `#27943`, `#28444`
- **Related Entries:** [`../software-tools/iroh.md`](../software-tools/iroh.md), [`../topics-concepts/multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`keyhive-subduction-local-first-e2ee.md`](keyhive-subduction-local-first-e2ee.md), [`dtn-bundle-protocol-rfc9171-sneakernet.md`](dtn-bundle-protocol-rfc9171-sneakernet.md)
- **Last Researched:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview & Motivation

**p2panda** is a modular, MIT/Apache-2.0 dual-licensed Rust toolkit for building offline-first, peer-to-peer applications without forcing a single monolithic database or CRDT. Rather than coupling networking, storage, access control, and encryption into one opinionated runtime, p2panda decomposes local-first infrastructure into composable crates layered directly on **Iroh 1.0** (`iroh.md`) and **SQLite**—making it directly relevant to Rust/Android/desktop apps and decentralized `id` / Fleet topologies.

## 2. Modular Crate Architecture & 2026 Evolution (Verified)

### Current Release State (`p2panda` 0.7.1, Late 2026)

- **Crate Registry (Verified):** `p2panda` reached **`0.7.1`** in late 2026 (MSRV Rust `1.96.0`, ~88.6 KiB top-level crate, `MIT OR Apache-2.0`) ([crates.io/crates/p2panda](https://crates.io/crates/p2panda/versions)).
- **Core Crate Decomposition ([p2panda.org](https://p2panda.org/)):**
  - `p2panda-core`: Append-only signed operation headers, `Signer`/`Provenance` traits, `AnyHeader`/`AnyOperation` type-erased containers, and `Cursor` log-height tracking.
  - `p2panda-net`: Data-type-agnostic P2P networking, gossip, and local-first sync—**upgraded to `iroh v1.0.0`** (`#1238`) with a **Sync session authoriser** for peer blocklists ([p2panda Releases](https://github.com/p2panda/p2panda/releases)).
  - `p2panda-discovery`: Confidential topic and node discovery without leaking group membership to relays.
  - `p2panda-sync`: Append-only log synchronization plus a **hackable `api` module** (`#1393`, `#1405`) exposing log-range streaming and topic log-height resolution for custom sync protocols.
  - `p2panda-blobs`: Large content-addressed file transfer and storage.
  - `p2panda-auth`: Convergent, offline-first **Access Control CRDT** for decentralized per-member permissions.
  - `p2panda-encryption` & `p2panda-spaces`: Decentralized group encryption (DCGKA) with post-compromise security, optional forward secrecy (`hpke-rs 0.6.1`), and multi-device `Space` management—identified by the maintainers as the final major feature before **p2panda v1.0** ([p2panda Releases](https://github.com/p2panda/p2panda/releases)).

### Key 2026 Protocol Stabilizations (Verified)

1. **Stabilized Operation Header & Postcard Wire Codec:** `p2panda-core` stabilized its operation header (`payload_size` and `seq_num` narrowed to `u32`, `version` to `u16`, wall-clock `timestamp` removed from the core header for determinism, strict canonical CBOR enforced when decoding headers/extensions `#1374`), while **all wire protocols migrated from CBOR to framed Postcard (`#1198`)** for faster, smaller Rust serialization ([p2panda Releases](https://github.com/p2panda/p2panda/releases)).
2. **Crash-Resilient SQLite Persistence:** Replaced in-memory test stores with SQLite-backed `CursorStore` (`#1104`, `#1022`) so nodes can replay event streams from any acknowledged cursor after sudden mobile/desktop crashes without losing operation ordering.

## 3. Production Proof Points & Design Trade-Offs

- **Real-World Deployments ([p2panda.org](https://p2panda.org/)):** **Dash Chat** (Tauri iOS/Android/Desktop offline-first encrypted P2P messenger built for internet shutdowns), **Toolkitty** (Tauri iOS/Android/Desktop collective calendar/resource coordinator), **Reflection** (GNOME GTK collaborative editor pairing p2panda with **Loro CRDT**), and **rhio** (P2P message router & file sync).
- **Trade-Offs vs. Willow & Automerge:**
  - _Strengths:_ Production Rust crates already running on **Iroh 1.0**, clean separation between transport/sync (`p2panda-net`/`p2panda-sync`) and data model (plug in Loro, Automerge, or custom event logs), built-in offline Access Control CRDT (`p2panda-auth`), and MIT/Apache-2.0 licensing.
  - _Limitations:_ Pre-1.0 (`0.7.x`) still ships breaking API changes ahead of v1; high MSRV (`Rust 1.96.0`); browser Wasm support is secondary to native Rust/Tauri (Android/iOS/Desktop) because `p2panda-net` relies on native Iroh QUIC sockets rather than browser WebTransport.

## 4. Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Buffered Out-of-Order Operations:** Under intermittent mesh sync, encrypted application messages can arrive before the corresponding `KeyAgreement` control message; p2panda buffers operations until key material arrives, which requires careful operation-ID assignment (`#1575`) and bounded buffer limits on low-RAM Android devices.
2. **SQLite Connection-Pool Contention:** Hard-coded SQLite pool limits broke in-memory/mobile embedding until removed (`#1581`); use WAL mode with explicit write-transaction batching on Android/Tauri.
3. **Browser Bridge Requirement:** Because browsers cannot open raw UDP/QUIC P2P sockets for Iroh directly, web clients must connect via a WebSocket/WebTransport bridge node or WebRTC relay when participating in a p2panda network.

## 5. Concrete Relevance to `developing-today/code`

- **Direct Blueprint for `id` & Fleet Native Peers (`#13926`, `#28444`):** Since `developing-today/code` already targets **Rust + Iroh + SQLite/Turso**, `p2panda-net` (on Iroh 1.0), `p2panda-auth` (offline Access Control CRDT), and `p2panda-spaces` (multi-device group encryption) provide ready-to-audit Rust crates for peer sync and offline permission convergence—or a clean architectural reference for `id`'s own `id-wants-protocol.md` and `CursorStore` replay model.
- **Postcard Wire Encoding & Canonical CBOR Headers:** Mirroring p2panda's split (strict canonical CBOR for signed/hashed headers + framed `postcard` for high-throughput Rust-to-Rust wire streams) avoids non-canonical signature bugs while maximizing sync throughput.

## 6. Primary Citations & Links

- p2panda Official Site & Crate Ecosystem: https://p2panda.org/
- p2panda GitHub Releases (Iroh 1.0, Postcard Codec, Header Stabilization & Spaces): https://github.com/p2panda/p2panda/releases
- `p2panda` Crate Versions (`0.7.1`, MSRV & License): https://crates.io/crates/p2panda/versions
