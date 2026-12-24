# `p2panda-discovery` Confidential Topics & `p2panda-blobs` (2026)

- **Slug**: `p2panda-discovery-confidential-topics-and-p2panda-blobs-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b060`
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Starter: `p2panda-discovery` PSI-Hash & `p2panda-blobs` vs. `iroh-blobs` for `id`](./p2panda-discovery-psi-and-blobs-vs-iroh-for-id-starter.md)
  - [p2panda 0.8 Hackable Sync API, Session Authoriser & Blobs (2026)](./p2panda-08-hackable-sync-api-session-authoriser-and-blobs-2026.md)
  - [p2panda Modular Rust Crates, Spaces Encryption & Non-Internet Sync (2026)](./p2panda-modular-rust-crates-spaces-encryption-and-non-internet-sync-2026.md)
  - [`iroh-blobs` 0.105 `Store::from_client` & `CrashConsistency` (2026 Refresh)](./iroh-blobs-0105-store-from-client-and-crash-consistency-redb-2026-refresh.md)

## Executive Summary

Within the modular **`p2panda` (`v0.8.3`, Dec 2026)** Rust workspace ([p2panda GitHub](https://github.com/p2panda/p2panda)), two crates solve critical local-first primitives without requiring global DHTs or rendezvous servers:

1. **`p2panda-discovery` (`0.7.1`, Oct 19, 2026; workspace actively unifying `Rng` in Dec 2026)**: Implements **confidential topic and node discovery** by combining **Private Set Intersection / Private Equality Testing (`psi_hash::PsiHashDiscoveryProtocol`)**—inspired by Willow—with an ambient, parallelizable **Random Walk (`random_walk::RandomWalker`)** peer-sampling strategy inspired by IPv8 ([p2panda-discovery docs.rs](https://docs.rs/p2panda-discovery)). Peers only learn topics they _already_ share, in linear time over salted/hashed secret topic IDs, over direct authenticated E2EE connections.
2. **`p2panda-blobs` (`v0.7.1`–`v0.8.3`, Dec 2026)**: A lightweight (~449 SLoC, `blake3` + `bao` verified streaming) networked blob store for importing, exporting, and streaming large files with in-memory and filesystem persistence ([p2panda-blobs crates.io](https://crates.io/crates/p2panda-blobs), [p2panda GitHub](https://github.com/p2panda/p2panda)).
3. **Production Integration (`p2panda-net`)**: Composes `p2panda-discovery` with an `iroh` Endpoint (QUIC, TLS 1.3, QAD, relay fallback), Erlang-style `Supervisor` actor trees, disabled-by-default mDNS (to prevent LAN metadata leakage), and node allow-lists ([p2panda-net docs.rs](https://docs.rs/p2panda-net)).

## Architecture & Protocol Design

### `p2panda-discovery`: Three-Component Confidential Discovery

Per the primary crate documentation ([p2panda-discovery docs.rs](https://docs.rs/p2panda-discovery)), discovery is factored into three decoupled subsystems:

1. **Peer Sampling (`random_walk::RandomWalker`)**: Selects a random bootstrap node from the local address book and performs a depth-first random walk with frequent resets to explore broadly without getting trapped in graph cycles. Applications can spawn multiple parallel walkers as an ambient background process.
2. **Confidential Exchange (`psi_hash::PsiHashDiscoveryProtocol`)**: Treats each topic as a high-entropy, randomly generated symmetric-key-like hash. Two nodes exchange salted BLAKE3 (`blake3 ^1.8.5`) hashes of their topic sets over a direct E2EE connection. Both parties learn only the intersection (`T1, T4`) in `$O(|T|)$` time without revealing non-overlapping topics (`T2, T3, T5`).
3. **Address Book (`p2panda-store`)**: Persists known nodes, transport addresses, and confidentially discovered topic associations. Because every node serves as a source of new peer info, no global DHT, DNS lookup, or central rendezvous server is required.

### `p2panda-blobs` & Broadcast-First Philosophy

- **Verified Streaming**: Uses BLAKE3 and Bao content-addressed streaming (`#bao`, `#blake3`, `#streaming`) for large files, supporting in-memory and filesystem storage ([p2panda-blobs crates.io](https://crates.io/crates/p2panda-blobs)).
- **Broadcast-Only & Post-Internet Compatibility**: The workspace keeps core data types transport-agnostic (CBOR, Ed25519, BLAKE3) so logs and blobs can move over QUIC/Iroh, BLE, LoRa, packet radio, or USB sticks, with experimental FFI via `p2panda-gobject` (GLib) and `p2panda-ffi` (UniFFI for Node.js, Python, Go) ([p2panda GitHub](https://github.com/p2panda/p2panda)).

## Design Trade-Offs

| Dimension                | `p2panda-discovery` (PSI-Hash + Random Walk)                                   | Mainline DHT / Rendezvous Server        | `iroh` Pkarr / DNS Discovery       |
| ------------------------ | ------------------------------------------------------------------------------ | --------------------------------------- | ---------------------------------- |
| Topic Confidentiality    | High (only shared high-entropy topics revealed)                                | Low (topic hashes visible to DHT nodes) | Node-ID lookup only (no topic PSI) |
| Central / Global Infra   | None (bootstrap peers + local address book)                                    | Public DHT swarm or rendezvous server   | DNS / Pkarr relay                  |
| Latency to First Peer    | Higher (ambient random-walk convergence)                                       | Medium (O(log N) DHT hops)              | Low (direct DNS/relay lookup)      |
| Low-Entropy Topic Safety | **Unsafe** (salted hash vulnerable to dictionary attack if topic isn't random) | Unsafe                                  | N/A                                |

## Failure Modes & Mitigations

1. **Low-Entropy Topic Dictionary Attacks**: `psi_hash` explicitly assumes every topic is a cryptographically random value; using human-readable strings (e.g., `"#general"`) allows an eavesdropping peer in the walk to brute-force topic hashes offline ([p2panda-discovery docs.rs](https://docs.rs/p2panda-discovery)). Always derive topic IDs via 256-bit CSPRNG or HKDF from group secrets.
2. **Non-Secret Network Identifiers (`#965`)**: `p2panda-net` notes that network partition identifiers are **not yet secret** (`#965`); combine confidential discovery with explicit **node allow-lists** for private family/team meshes ([p2panda-net docs.rs](https://docs.rs/p2panda-net)).
3. **Pre-1.0 API Churn & Rust MSRV**: The repository warns APIs are pre-`1.0.0` and subject to breaking changes, and `p2panda-blobs 0.7.1` already tracks a very recent Rust MSRV (`1.96.0`) ([p2panda GitHub](https://github.com/p2panda/p2panda), [p2panda-blobs crates.io](https://crates.io/crates/p2panda-blobs)).
4. **Disconnected Graph Islands**: Pure random walks cannot bridge completely partitioned clusters without at least one shared bootstrap peer or out-of-band address-book exchange.

## Relevance to `developing-today/code` (`id`, `Super`, `Fleet`)

- **Confidential Group/Document Discovery in `id`**: Adopting `p2panda-discovery`'s `PsiHashDiscoveryProtocol` pattern over `id`'s existing `iroh` E2EE connections lets peers discover shared private document/space IDs without leaking unrelated workspaces to mutual contacts or relays.
- **Blob Layer Selection**: For `id` and `Fleet`, **`iroh-blobs 0.105`** remains the stronger primary blob engine (richer `CrashConsistency`, `Store::from_client`, `irpc 1.0`, tag GC), while `p2panda-discovery` is cleanly composable _independently_ as a standalone crate without buying into the full `p2panda` stack.
- **Android Privacy Default**: Mirror `p2panda-net`'s policy of **disabling mDNS by default** until the user explicitly grants Android 17's `ACCESS_LOCAL_NETWORK` permission.

## Epistemic Classification

- **Verified Facts**: `p2panda v0.8.3` (Dec 2026) workspace layout, `p2panda-discovery 0.7.1` (Oct 19, 2026) `PsiHashDiscoveryProtocol` + `RandomWalker` + `blake3 ^1.8.5`, `p2panda-net` Erlang-style `Supervisor` / disabled-by-default mDNS / `#965` non-secret network IDs, and `p2panda-blobs` BLAKE3/Bao ~449 SLoC crate metadata.
- **Vendor / Project Claims**: Broadcast-only compatibility across shortwave/packet radio/LoRa/BLE and "minimal friction" modularity are stated design goals in the `p2panda` README.
- **Speculation / Open Questions**: Exact release date for `p2panda v1.0.0` API stabilization and whether `p2panda-discovery` will add stronger OPRF-based PSI for lower-entropy topics.

## Primary Citations

- [p2panda/p2panda Repository (`v0.8.3`) — GitHub](https://github.com/p2panda/p2panda)
- [p2panda_discovery (`0.7.1`) Documentation — Docs.rs](https://docs.rs/p2panda-discovery)
- [p2panda_net Documentation — Docs.rs](https://docs.rs/p2panda-net)
- [p2panda-blobs Crate Metadata — Crates.io](https://crates.io/crates/p2panda-blobs)
