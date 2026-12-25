# p2panda 0.8.x Modular Local-First Stack (`p2panda-core`, `p2panda-auth`, `p2panda-spaces`, `p2panda-discovery`)

- **Slug**: `p2panda-08-auth-crdt-spaces-discovery`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Related Items**:
  - [p2panda-discovery Confidential Topic Routing](./p2panda-discovery-confidential-topic-routing.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)
  - [Automerge 3.5, Hexane, Samod & Sedimentree](../software-tools/automerge3-hexane-samod-sedimentree.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Security Fail-Closed & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## 1. Executive Summary & Evolution

**p2panda** (`p2panda.org`, dual-licensed MIT / Apache-2.0, funded across EU Horizon 2020 NGI-POINTER, NGI-ASSURE, NGI0-ENTRUST, and NGI0-COMMONS grants) is a modular Rust toolkit for building privacy-respecting, local-first peer-to-peer applications without framework lock-in. Rather than prescribing a single monolithic database or CRDT, p2panda decomposes the local-first stack into small, composable crates (currently at **`0.8.1`–`0.8.2`** in late 2026, MSRV Rust `1.96.0`):

- **`p2panda-core` (v0.8.2, ~2.9K SLoC)**: CBOR-encoded, Ed25519-signed, BLAKE3-hashed single-writer append-only logs (`Operation` = signed `Header` + detachable `Body`).
- **`p2panda-store`**: Storage traits with SQLite backends for local append-only logs and indexes.
- **`p2panda-sync` (v0.8.1)**: Local-first sync protocols for append-only logs plus extensible sync traits, informed by September 2026 **Dash Router** work on multi-context / intermittent networking.
- **`p2panda-net`**: Data-type-agnostic P2P networking, gossip, allow-lists, and transport over **Iroh** (QUIC/TLS) while remaining broadcast-compatible with non-internet media (e.g., packet radio, BLE, local mesh).
- **`p2panda-discovery` (v0.8.2, ~1.1K SLoC)**: [Confidential topic and node discovery](./p2panda-discovery-confidential-topic-routing.md) using Private Equality Testing (PET) / PSI over random-walk peer sampling—avoiding global DHT topic leaks.
- **`p2panda-auth` (v0.8.1)**: Decentralized, offline-first group management with fine-grained per-member permissions implemented as a **convergent Access Control CRDT** (using `petgraph` DAG structures).
- **`p2panda-encryption` (v0.8.1) & `p2panda-spaces` (v0.8.1)**: Decentralized group/data encryption with post-compromise security (PCS) and optional forward secrecy (FS), composed into `p2panda-spaces` for multi-device user groups.
- **`p2panda-blobs`**: Efficient replication of large binary files.

## 2. Architecture & Design Trade-offs

### Header/Body Separation & Off-Chain Deletion

Every `p2panda-core` operation splits its signed `Header` (metadata, BLAKE3 payload hash, sequence number, backlink, optional extensions) from its `Body` (application payload).

- **Prioritized Metadata Sync**: Headers can sync over constrained or high-latency links first while bodies load lazily.
- **GDPR / Pruning Support**: Bodies can be deleted independently without breaking the cryptographic hash-chain of the log, and the `prune` header extension marks truncation points where all preceding operations may be garbage-collected.
- **Fork Tolerance**: Single-writer logs tolerate accidental or adversarial forks (e.g., cloned device keys) and combine across authors for multi-writer CRDTs.

### Convergent Access Control CRDT (`p2panda-auth`) & Multi-Device `p2panda-spaces`

Traditional RBAC/ReBAC systems assume a central authority or total ordering of permission changes. `p2panda-auth` models group membership and per-member capabilities as a DAG-based CRDT so two administrators offline on separate partitions can add/remove members concurrently and deterministically converge upon reconnection. `p2panda-spaces` layers `p2panda-auth` + `p2panda-encryption` + `p2panda-store` to give multi-device users a unified encrypted "space" abstraction.

### Trade-offs

- **Composability vs. Integration Effort**: Because p2panda is CRDT-agnostic (for instance, the GNOME **Reflection** text editor pairs p2panda networking with Loro CRDT), teams must wire their own application state machine, indexing, and conflict UX.
- **Pre-1.0 Instability**: Every `0.8.x` crate carries an explicit stability warning that core types and APIs may break prior to `v1.0.0`, and MSRV is aggressive (`Rust 1.96.0`).
- **Browser/Web Gap**: Native Rust desktop/mobile (Tauri, Flutter) is first-class; browser/Wasm support is not a primary stated target because Iroh/QUIC direct sockets and local SQLite persistence assume native runtimes.

## 3. Current State & Real-World Deployments (Late 2026)

| Project           | Stack                                     | Use Case                                                               | Status (Verified 2026)   |
| :---------------- | :---------------------------------------- | :--------------------------------------------------------------------- | :----------------------- |
| **Dash Chat**     | p2panda + Tauri (iOS, Android, Desktop)   | Offline-first E2EE P2P messaging during internet shutdowns / disasters | Active (`p2panda.org`)   |
| **Toolkitty**     | p2panda + Tauri (iOS, Android, Desktop)   | Autonomous collective resource & shared calendar coordination          | Active (`p2panda.org`)   |
| **Reflection**    | p2panda + GTK + Loro CRDT                 | Local-first collaborative text editor (GNOME collaboration)            | Active (`p2panda.org`)   |
| **rhio**          | p2panda + HIRO collaboration              | Decentralized message router and large-file replication                | Active (`p2panda.org`)   |
| **Meli Bees App** | p2panda (`aquadoggo`) + Flutter (Android) | Amazon Meliponini bee species sighting & cataloging                    | Deployed (`p2panda.org`) |

_Note on Benchmarks_: Public p2panda documentation emphasizes protocol correctness, crash resilience, and small crate footprint (`p2panda-core` is 2.9K SLoC / 40.1 KiB; `p2panda-discovery` is 1.1K SLoC / 32.5 KiB) rather than published throughput/latency microbenchmarks; throughput in `p2panda-net` is bounded primarily by underlying Iroh/QUIC transport and SQLite WAL commit rates (inference; verify via dedicated benchmarks before high-rate telemetry use).

## 4. Failure Modes & Security Considerations

- **Concurrent Admin Revocation Races**: In any offline-first Access Control CRDT, if Admin A revokes Member B while Member B concurrently writes data or promotes Member C, deterministic resolution rules (e.g., strong-remove / mutual-revocation tie-breakers) must be enforced uniformly at the application validation layer, or replicas will diverge on accepted payloads.
- **Crash Consistency Between Stream & Store**: Writing to an append-only log while updating derived SQLite projections can leave partial state on sudden power loss; p2panda's July 2025 stream-processing work explicitly addresses atomic transaction boundaries.
- **Allow-List Hygiene**: `p2panda-discovery` prevents leaking topic hashes to untrusted peers only when paired with `p2panda-net` allow-lists and authenticated E2EE peer connections; misconfigured open relays can still observe social-graph connection metadata.

## 5. Cross-Platform, Wasm & Android Implications

- **Android & iOS**: Proven in production via Tauri (Dash Chat, Toolkitty) and Flutter (Meli Bees). Pure-Rust crates (`p2panda-core`, `p2panda-auth`, `p2panda-encryption`) cross-compile cleanly to `aarch64-linux-android` via `cargo-ndk` / `cargo-zigbuild`.
- **Wasm**: `p2panda-core` (CBOR, Ed25519, BLAKE3) is portable to Wasm, but `p2panda-net` (Iroh QUIC) and `p2panda-store` (native SQLite) require browser transport/storage shims (WebTransport/WebRTC + OPFS/IndexedDB).

## 6. Relevance to `developing-today/code` (`id`, Launchpad, Super, Fleet, Cloudflare/Nix)

- **Detached Header/Body Logs for `id` & `Fleet`**: Separating signed metadata headers from deletable binary payloads directly mirrors `id`'s need for verifiable audit trails paired with right-to-erasure / retention pruning.
- **Offline-First Group Auth (`p2panda-auth`)**: Valuable reference design alongside Zanzibar/SpiceDB when `Fleet` or `id` nodes must enforce group permissions during disconnected edge operation before reconnecting to central AuthZ.
- **Iroh Synergy**: Because `p2panda-net` builds directly on [Iroh](../software-tools/iroh.md), adopting Iroh as a shared P2P carrier keeps p2panda's `p2panda-discovery` and `p2panda-spaces` crates incrementally adoptable without introducing a second transport stack.

## 7. Primary Citations & Links

- [p2panda Official Site & Project Directory](https://p2panda.org/)
- [p2panda/p2panda GitHub Monorepo](https://github.com/p2panda/p2panda)
- [p2panda-core v0.8.2 on crates.io](https://crates.io/crates/p2panda-core)
- [p2panda-core API Documentation (docs.rs)](https://docs.rs/p2panda-core)
- [p2panda-discovery v0.8.2 on crates.io](https://crates.io/crates/p2panda-discovery)
- [p2panda-spaces v0.8.1 on docs.rs](https://docs.rs/crate/p2panda-spaces/latest)
- [p2panda Protocol Profile (OpenHaven, Oct 2026)](https://openhaven.net/protocols/p2panda/)
