# Waku to Logos Messaging / Logos Delivery (`v0.41`, 2025–2026): RLN v2 Zero-Knowledge Spam Protection, LightPush/Filter/Store, de-MLS, and libp2p Mixnet vs. `iroh-gossip` and `p2panda` for `id`

- **Category:** `decentralization-and-protocols` (Research Library Lane 2)
- **Status:** Researched (`2026-12-29`)
- **Next Refresh:** `2027-03-29` (track `logos-delivery` post-`v0.41` / `nim-libp2p v2` stability, `de-mls` multi-steward testnet completion, and Zerokit `rln-wasm` circuit size optimizations)
- **Program Relevance:** `id` (Iroh/Android/Wasm spam resistance, offline store-and-forward, decentralized MLS), `Fleet`, `Launchpad`
- **Related Catalog Articles:**
  - [Iroh-Gossip 0.10.2 to 0.10.3 (Nov 2026): HyParView, Plumtree, and Sans-IO State Machine](./iroh-gossip-0102-to-0103-nov-2026-hyparview-plumtree-sans-io-state-machine-slow-peer-send-queues-and-irpc-removal-for-id-and-fleet-2026.md)
  - [p2panda 0.8.3 (Dec 2026): Supervisor Actors, Unified Core, and UniFFI Gaps](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md)
  - [Bao-Tree 16 KiB Outboard Bitfields and Willow'25 Range Reconciliation](./bao-tree-16kib-outboard-bitfields-and-willow25-range-reconciliation-2026.md)
  - [OpenMLS 0.7 to 0.9 and RFC 9420 (2025–2026)](./openmls-07-to-09-and-rfc9420-2025-2026-treekem-libcrux-pq-interop-breaks-and-storage-migration-2026.md)
  - [Nostr NIP-44, NIP-59, and Marmot MLS (2025–2026): Decentralized Commit Races](./nostr-nip44-nip59-and-marmot-mls-2025-2026-mdk-audit-dual-layer-exporter-secret-encryption-and-decentralized-commit-races-2026.md)
  - [Nym Mixnet (2025–2026): 5-Hop Sphinx, SURBs, and zk-nyms](./nym-mixnet-2025-2026-rust-5hop-sphinx-surbs-zk-nyms-nym-sdk-1216-smolmix-nym-bridges-and-amneziawg-dvpn-vs-arti-veilid-and-gotatun-daita-for-id-and-fleet-2026.md)
  - [Briar 1.5.24 and Bramble (2025–2026): Offline P2P Sync and Android Trade-Offs](./briar-1524-and-bramble-2025-2026-offline-p2p-sync-tor-bluetooth-maintenance-mode-and-android-tradeoffs-2026.md)

## 1. Executive Summary

Originated in 2020 as Status's Whisper successor, **Waku** spent 2025–2026 consolidating into **Logos Messaging / Logos Delivery** (`logos-messaging/logos-delivery`, formerly `status-im/nim-waku`, reaching **`v0.41.1`** in December 2026 on top of **`nim-libp2p v2.0.0`**). Rather than relying on a single monolithic gossip layer, Logos Messaging separates **full relay nodes** (GossipSub mesh + PostgreSQL-backed Store) from **resource-restricted edge clients** (mobile/Android and browser/Wasm using **LightPush**, **Filter**, and **Store**), while introducing three cryptographically ambitious subsystems in 2026:

1. **RLN v2 (`Zerokit v3.1.0`, Rust + C FFI + Wasm):** Zero-knowledge Rate-Limiting Nullifiers over Poseidon/Poseidon2 on BN254 that enforce per-epoch message quotas across anonymous GossipSub relays and slash spammers' secrets on double-signaling—now with multi-burn proofs, delinked membership allocation, and mixnet DoS protection.
2. **de-MLS (`crates.io/crates/de-mls`):** A pure-Rust, consensus-abstracted decentralized multi-steward RFC 9420 MLS group management layer (decoupled from `libwaku` via a feature flag, sync-first without a `tokio` runtime dependency).
3. **libp2p Mixnet:** Early anonymous multi-hop message routing integrated with `extended-kad-disco` and RLN DoS/Sybil protection.

**Bottom line for `developing-today/code`:** `id` should **not** replace its Rust-native **Iroh / `iroh-gossip` / Willow / BLAKE3** stack with Nim-based `logos-delivery` (`libwaku` C FFI adds cross-compilation complexity and libp2p runtime duplication). However, **two Rust-native building blocks from the Logos/Vac ecosystem are directly reusable or informative for `id` and `Fleet`**: (a) **Zerokit `v3.1.0` (`rln` / `rln-wasm`)** as a drop-in zero-knowledge rate limiter for open/public gossip or relay rooms without sacrificing peer privacy, and (b) **`de-mls`'s consensus-abstracted multi-steward RFC 9420 pattern** (plus Waku's **LightPush/Filter/Store** separation for Android Doze clients).

## 2. History, Rebranding & Current State (2025–2026)

| Date             | Milestone                                                                                                                                                     | Verification Status                                                                                                                                                       |
| :--------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **2020**         | Waku v2 launched by Status/Vac as a modular libp2p replacement for Ethereum Whisper                                                                           | Verified ([OpenHaven](https://openhaven.net/protocols/waku/))                                                                                                             |
| **Feb 2026**     | Multi-burn RLN, `rln-prover` (Postgres/`sqlx`), `rln-aggregator` slashing, `de-MLS` Rust API (`crates.io`), and `LogosDelivery` C FFI (`#3709`/`#3710`)       | Verified ([Logos Weekly 2026-02-09](https://roadmap.logos.co/reports/weekly/2026-02-09), [anoncomms-pm#5](https://github.com/logos-co/anoncomms-pm/issues/5))             |
| **Apr 2026**     | `de-MLS` multi-steward API milestone closed (Rust API shipped; C bindings explicitly deferred)                                                                | Verified ([anoncomms-pm#5](https://github.com/logos-co/anoncomms-pm/issues/5), [Logos LIP](https://lip.logos.co/anoncomms/raw/decentralized-mls-offchain-consensus.html)) |
| **Jun 2026**     | `logos-delivery` bumped to **`nim-libp2p v2.0.0`**; `de-MLS` integrated into `logos-messaging/libchat`                                                        | Verified ([Logos Messaging Weekly](https://roadmap.logos.co/messaging/updates/2026-06-15))                                                                                |
| **Aug 20, 2026** | Legacy `waku-org/nwaku-compose` archived (superseded by `logos-messaging` deployment repos)                                                                   | Verified ([GitHub Archive](https://github.com/waku-org/nwaku-compose))                                                                                                    |
| **Oct 2026**     | Logos Delivery Target Architecture agreed; `v0.39.2` released (`2026-10-13`)                                                                                  | Verified ([Logos Milestones](https://roadmap.logos.co/messaging/roadmap/milestones/), [OpenHaven](https://openhaven.net/protocols/waku/))                                 |
| **Dec 2, 2026**  | **Logos Delivery `v0.41.1`** released (`quay.io/wakuorg/nwaku-pr:v0.41.1`) with updated Kademlia bootstrap peer IDs; `de-MLS` multi-steward RFC ~70% complete | Verified ([GitHub Releases](https://github.com/status-im/nim-waku/releases), [de-MLS Testnet Roadmap](https://roadmap.vac.dev/acz/ift/2025q4-de-mls-testnet))             |

## 3. Protocol Architecture Deep Dive

### 3.1 Core Messaging Layer (`10/WAKU2` & `logos-delivery`)

Logos Messaging splits transport/routing (`pubsubTopic`, GossipSub mesh sharding) from application-level filtering (`contentTopic`) ([10/WAKU2](https://dev-lip.logos.co/messaging/standards/core/10/waku2.html), [36/WAKU2-BINDINGS-API](https://dev-lip.logos.co/messaging/standards/core/36/bindings-api.html)):

- **Relay (`11/WAKU2-RELAY`):** Full nodes form a libp2p GossipSub mesh (`d=6`, `dLow=5`, `dHigh=12`, `dScore=4`, `dOut=2`, `historyLength=5`, `historyGossip=3`, `dLazy=6`, `gossipFactor=0.25`). Messages carry `{ payload, contentTopic, version, timestamp }` (Unix nanoseconds).
- **LightPush (`19/WAKU2-LIGHTPUSH`):** Resource-restricted clients (mobile/browser) send a single request-response RPC to a service peer, which validates and publishes the message into the GossipSub Relay mesh on the client's behalf ([19/WAKU2-LIGHTPUSH](https://dev-lip.logos.co/messaging/standards/core/19/lightpush.html)).
- **Filter (`12/WAKU2-FILTER`):** Edge clients register specific `contentTopic` filters with a service node and receive only matching pushed messages—avoiding the bandwidth and battery penalty of participating in a 6-peer GossipSub mesh ([12/WAKU2-FILTER](https://dev-lip.logos.co/messaging/standards/core/12/filter.html)).
- **Store (`13/WAKU2-STORE`):** Service nodes persist relay traffic into **PostgreSQL** (with configurable retention/disk caps) and serve historical catch-up queries via `StoreQuery` (`pubsubTopic`, `contentFilters`, nanosecond `startTime`/`endTime`, and cursor-based `PagingOptions` with `{ digest, receiverTime, senderTime }`) ([36/WAKU2-BINDINGS-API](https://dev-lip.logos.co/messaging/standards/core/36/bindings-api.html), [nwaku-compose](https://github.com/waku-org/nwaku-compose)).
- **Bindings (`36/WAKU2-BINDINGS-API`):** Exposes an asynchronous C callback ABI (`typedef void (*WakuCallBack)(const char* msg, size_t len_0)`) emitting JSON-serialized `JsonSignal` / `JsonMessageEvent` payloads over `libwaku` / `LogosDelivery`.

### 3.2 RLN v2 & Zerokit `v3.1.0` (Zero-Knowledge Rate Limiting)

Open P2P pubsub meshes suffer from an inherent tension: **identity-based rate limits destroy sender anonymity, while anonymous relays invite trivial DoS flooding**. Waku's **RLN Relay** (`17/WAKU2-RLN-RELAY`, `32/RLN-V1`, and RLN-V2 in **Zerokit `v3.1.0`**) solves this via zero-knowledge proofs ([17/WAKU2-RLN-RELAY](https://lip.logos.co/messaging/core/draft/17/rln-relay.html), [32/RLN-V1](https://lip.logos.co/anoncomms/draft/32/rln-v1.html), [Zerokit API](https://lip.logos.co/anoncomms/raw/zerokit-api.html)):

- **Mechanism:** Registered members hold an identity secret committed as a leaf in a shared Merkle tree. Each published message attaches a ZK proof proving membership in the Merkle root and binding a deterministic nullifier to `[Epoch, RLN Identifier, message_id]`. Exceeding the epoch quota reuses a secret-sharing polynomial point, allowing any observing relay or `rln-aggregator` slasher to mathematically recover the spammer's secret and slash/deny-list the membership without ever learning honest users' identities.
- **Zerokit `v3.1.0` Rust Workspace:** Four unified crates (`rln`, `zerokit_utils`, `rln-wasm`, `rln-cli`) supporting both **Poseidon** and **Poseidon2** (HorizenLabs BN254 permutation, `[inputs.., 0]` capacity-last layout, **~2× faster natively** than Poseidon).
- **Stateful vs. Stateless Type-Level Separation:** `RLN<Stateful<T>, ZkProof>` embeds a Merkle tree; `RLN<Stateless, ZkProof>` carries no tree and accepts external Merkle proofs/roots—critical for constrained clients.
- **2026 Enhancements:** Multi-burn RLN (burning multiple message IDs in a single proof for bursty payloads), delinked membership allocation services (separating payment from registration), Postgres/`sqlx`-backed `rln-prover` for shared prover fleets, and RLN DoS protection adapted for the experimental **libp2p Mixnet** ([Logos Weekly 2026-02-09](https://roadmap.logos.co/reports/weekly/2026-02-09), [RLN DoS Protection for Mixnet](https://lip.logos.co/anoncomms/raw/mix-dos-protection-rln.html)).

### 3.3 de-MLS (Decentralized Multi-Steward RFC 9420 MLS)

Standard RFC 9420 MLS assumes a centralized Delivery Service (DS) to totally order `Commit` messages; in P2P networks, concurrent commits fork group state (a problem also studied in our Marmot MLS article). **de-MLS** (`github.com/vacp2p/de-mls`, `crates.io/crates/de-mls`) addresses this by introducing **multi-steward off-chain consensus** ([anoncomms-pm#5](https://github.com/logos-co/anoncomms-pm/issues/5), [DECENTRALIZED-MLS-OFFCHAIN-CONSENSUS](https://lip.logos.co/anoncomms/raw/decentralized-mls-offchain-consensus.html)):

- **Abstracted Consensus Trait:** Group lifecycle and steward batch proposals live in `src/core/api.rs`, while consensus voting, dispatch, and event handling sit cleanly behind `src/core/consensus.rs`.
- **Transport-Agnostic Sync Rust Core:** Compiles and tests completely **without `libwaku`** (Waku is an optional `waku` feature flag) and runs **synchronously without `tokio`**, making it embeddable inside non-async Rust engines or UniFFI mobile cores.

## 4. Design Trade-Offs, Failure Modes & Operational Caveats

1. **Nim Core + C FFI Overhead vs. Rust Ecosystem:** While Zerokit (`rln`) and `de-mls` are pure Rust, the flagship delivery node (`logos-delivery`) is written in **Nim** (`nim-libp2p v2.0.0`). Embedding `libwaku` via C JSON callbacks (`36/WAKU2-BINDINGS-API`) introduces JSON serialization overhead, Nim GC/ARC bridging, and heavier Android/iOS cross-compilation than a single-language Rust stack like Iroh.
2. **Wasm RLN Circuit Payload & Stateless Constraint:** Per the [Zerokit `v3.1.0` API spec](https://lip.logos.co/anoncomms/raw/zerokit-api.html), **`WasmRLN` is stateless-only** and bundles **zero default circuit resources**. Browser/Wasm clients must download and inject `zkey_data` and `graph_data` byte buffers at runtime (`WasmRLN.newWithParams(...)`) and fetch Merkle proofs externally—adding startup bandwidth and client-side proving latency on low-end mobile browsers.
3. **Store Node Centralization & Retention Gaps:** `13/WAKU2-STORE` relies on volunteer or operator-run PostgreSQL nodes with finite disk retention (`STORAGE_SIZE`). Unlike Willow's 3D range-based set reconciliation (where any two peers symmetrically sync missing ranges), offline Waku clients depend on reachable Store nodes that happened to retain the relevant `pubsubTopic` window.
4. **RLN Membership Bootstrapping & Keystore Churn:** RLN v2 requires membership registration (historically on-chain or via an allocation service) and strict epoch clock synchronization. Protocol upgrades can require wiping local keystores and re-registering RLN memberships ([nwaku-compose](https://github.com/waku-org/nwaku-compose)).
5. **Maturity Boundaries (Dec 2026):** `logos-delivery v0.41.1` and `17/WAKU2-RLN-RELAY` remain pre-1.0 / draft specs; `de-MLS`'s multi-steward RFC is ~70% complete on testnet (`2025q4-de-mls-testnet`), its C bindings were not delivered, and the libp2p mixnet is still in early simulation/demo stages.

## 5. Comparative Matrix: P2P PubSub, Offline Sync & Spam Resistance (Late 2026)

| Stack                                        | Transport & Overlay                                    | Spam / DoS Protection                                | Mobile / Offline Sync Model                                       | Group E2EE                                         | Primary Language & License                              |
| :------------------------------------------- | :----------------------------------------------------- | :--------------------------------------------------- | :---------------------------------------------------------------- | :------------------------------------------------- | :------------------------------------------------------ |
| **Logos Messaging (`logos-delivery v0.41`)** | `nim-libp2p v2` GossipSub + experimental libp2p mixnet | **RLN v2** (Zerokit `v3.1.0` ZK-SNARKs + slashing)   | **LightPush + Filter + Store** (Postgres service nodes)           | **de-MLS** (multi-steward RFC 9420, Rust)          | Nim (delivery) + Rust (Zerokit, de-MLS); MIT/Apache-2.0 |
| **`iroh-gossip v0.10.3` + `iroh-blobs`**     | QUIC + Iroh relays; HyParView + Plumtree sans-IO       | App-layer / topic admission (no built-in ZK RLN)     | Direct QUIC hole-punching + relay fallback; Willow/blobs for sync | External (OpenMLS / Keyhive / app-layer)           | **Pure Rust**; MIT/Apache-2.0                           |
| **`p2panda v0.8.3`**                         | Modular Rust transport + confidential topic discovery  | Session Authoriser (capability/identity checks)      | Append-only logs + blobs; explicit Android Doze budgeting         | Built-in `p2panda-encryption` (DCGKA/MLS-inspired) | **Pure Rust**; MIT/Apache-2.0                           |
| **Nym Mixnet (`nym-sdk 1.21.6`)**            | 5-hop Sphinx mixnet + SURBs                            | **zk-nyms** (blinded e-cash credentials)             | Mixnet gateway inbox (high latency: ~hundreds of ms)              | App-layer E2EE + Sphinx metadata privacy           | **Pure Rust**; Apache-2.0 / GPLv3                       |
| **Briar / Bramble (`1.5.24`)**               | Tor v3 + Bluetooth + Wi-Fi LAN                         | Strict bilateral contact allowlists (no open pubsub) | Opportunistic store-and-forward sync (maintenance mode)           | Bramble Transport/Sync crypto                      | Java/Kotlin (Android); GPLv3                            |

## 6. Cross-Platform, Wasm & Android Implications

- **Android (Doze & Battery):** Waku's explicit split between **Relay** (always-on mesh peers) and **LightPush/Filter/Store** (edge clients) is a textbook design for Android Doze—an Android client never needs to maintain 6–12 GossipSub mesh connections or forward strangers' traffic. However, running `libwaku` on Android requires shipping a Nim shared library across ABIs (`arm64-v8a`, `armeabi-v7a`) and marshaling JSON across C FFI.
- **Browser / Wasm:** `WasmRLN` (`rln-wasm` `v3.1.0`) works cleanly in browser Wasm once `zkey_data` and `graph_data` are cached (e.g., via Cache API / IndexedDB), and supports `generatePartialProof()` + `finishProof()` to split heavy witness work off the critical send path. Using `Poseidon2` cuts proving overhead roughly in half compared to Poseidon v1 on native targets.
- **Pure-Rust Portability (`de-mls` & `rln`):** Because both `zerokit/rln` and `de-mls` are pure Rust without mandatory `libwaku` or `tokio` coupling, they can compile cleanly alongside `id`'s existing Rust workspace for desktop, Android (UniFFI), and Wasm (`wasm32-unknown-unknown`) targets.

## 7. Concrete Relevance to `developing-today/code`

- **`id` (Iroh + Willow + Android/Wasm):**
  1. **Keep Iroh/Willow as the primary transport & sync engine:** Do **not** adopt `logos-delivery` / `libwaku`; duplicating libp2p + Nim FFI alongside Iroh QUIC adds binary bloat and maintenance risk without improving direct-peer sync over Willow'25 + BLAKE3/Bao.
  2. **Evaluate `zerokit` (`rln` `v3.1.0` with Poseidon2) for public `iroh-gossip` / relay spam defense:** When `id` opens public discovery topics, community channels, or shared relay rooms where capability-only allowlists don't apply, attaching a stateless `RLN-V2` proof to `iroh-gossip` frames gives anonymous, cryptographically enforceable rate limiting—including browser Wasm support via `rln-wasm` with precomputed partial proofs.
  3. **Study `de-mls` (`src/core/consensus.rs`) for decentralized group commit ordering:** `de-mls`'s sync-first, transport-agnostic Rust trait for multi-steward MLS commit voting is directly applicable if `id` adopts OpenMLS over `iroh-gossip` / Willow without a central Delivery Service.
  4. **Mirror the LightPush/Filter/Store boundary for Android Doze:** For battery-constrained `id` Android nodes, treat always-on homelab/Fleet peers as optional **Filter + Store** helpers rather than forcing mobile devices into full Plumtree/HyParView relay duties.
- **`Fleet` & `Launchpad`:** Always-on `Fleet` nodes (or homelab Talos pods) can act as lightweight Store/relay helpers with PostgreSQL or redb retention policies, applying the same RLN-style anonymous rate-limiting tokens at public ingress boundaries.

## 8. Primary Sources & References

1. Logos LIP — [10/WAKU2 Core Protocol Specification](https://dev-lip.logos.co/messaging/standards/core/10/waku2.html)
2. Logos LIP — [12/WAKU2-FILTER](https://dev-lip.logos.co/messaging/standards/core/12/filter.html) & [19/WAKU2-LIGHTPUSH](https://dev-lip.logos.co/messaging/standards/core/19/lightpush.html)
3. Logos LIP — [36/WAKU2-BINDINGS-API](https://dev-lip.logos.co/messaging/standards/core/36/bindings-api.html)
4. Logos LIP — [17/WAKU2-RLN-RELAY](https://lip.logos.co/messaging/core/draft/17/rln-relay.html) & [32/RLN-V1](https://lip.logos.co/anoncomms/draft/32/rln-v1.html)
5. Logos LIP — [Zerokit API (`v3.1.0`, RLN-V2 Rust/FFI/Wasm & Poseidon2)](https://lip.logos.co/anoncomms/raw/zerokit-api.html)
6. Logos LIP — [RLN DoS Protection for Mixnet](https://lip.logos.co/anoncomms/raw/mix-dos-protection-rln.html)
7. Logos LIP — [DECENTRALIZED-MLS-OFFCHAIN-CONSENSUS](https://lip.logos.co/anoncomms/raw/decentralized-mls-offchain-consensus.html)
8. GitHub (`logos-co/anoncomms-pm#5`) — [Specify and implement de-MLS API (`crates.io/crates/de-mls`)](https://github.com/logos-co/anoncomms-pm/issues/5)
9. Logos Project Roadmaps — [Logos Collective Weekly Summary (2026-02-09)](https://roadmap.logos.co/reports/weekly/2026-02-09), [Messaging Weekly (2026-06-15)](https://roadmap.logos.co/messaging/updates/2026-06-15), & [Messaging Milestones](https://roadmap.logos.co/messaging/roadmap/milestones/)
10. GitHub (`logos-messaging/logos-delivery` / `status-im/nim-waku`) — [Releases (`v0.41.1`, Dec 2026)](https://github.com/status-im/nim-waku/releases) & [Archived `nwaku-compose`](https://github.com/waku-org/nwaku-compose)
11. Vac / IFT-TS Roadmap — [de-MLS Testnet Status (Dec 18, 2026)](https://roadmap.vac.dev/acz/ift/2025q4-de-mls-testnet) & [Messaging Testing](https://roadmap.vac.dev/qa/messaging/2026q1-messaging-testing)
12. OpenHaven Protocol Audit — [Waku / Logos Delivery Overview (Oct 29, 2026)](https://openhaven.net/protocols/waku/)
