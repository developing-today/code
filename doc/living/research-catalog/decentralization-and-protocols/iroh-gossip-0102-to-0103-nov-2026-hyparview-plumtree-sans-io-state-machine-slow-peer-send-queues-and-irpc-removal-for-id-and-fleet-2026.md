# `iroh-gossip` 0.102–0.103 (Nov 2026): HyParView + Plumtree Sans-IO State Machine, Slow-Peer Send Queues, `irpc` Removal, and Epidemic Broadcast Trees for `id` and `Fleet`

**Status:** Living Research Entry (Last verified: December 2026)
**Lane:** Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2`)
**Related Issues:** `#20785`
**Scope:** [`iroh-gossip`](https://lib.rs/crates/iroh-gossip) (`0.97.0`–`0.103.0`, March – November 16, 2026; MIT/Apache-2.0, ~14K SLoC, ~183.5k monthly downloads), its two-layer **HyParView** (DSN 2007) partial-view membership + **Plumtree** (SRDS 2007) epidemic broadcast tree architecture, the `0.102.0`–`0.103.0` production hardening overhaul (non-blocking per-peer send queues, `IO` trait sans-IO decoupling, `irpc` removal, `Builder::max_peer_streams`, active-view refill backoff, and paper-claim verification tests), and concrete adoption patterns for `id`, `Fleet`, and `Super`.

## 1. Executive Summary

[`iroh-gossip`](https://lib.rs/crates/iroh-gossip) (maintained by `n0-computer`, MIT/Apache-2.0, ~183,553 downloads/month, ~14K SLoC) implements topic-scoped publish-subscribe broadcast over [`iroh`](https://thedarkmonster.com/files/iroh.html) QUIC connections using **32-byte `TopicId` swarms** routed via ALPN (`iroh_gossip::ALPN`). Rather than maintaining a full mesh (which breaks down past ~50–100 nodes) or relying on central message brokers, `iroh-gossip` pairs two classic distributed-systems protocols: **HyParView** (Leitão, Pereira, & Rodrigues, DSN 2007) for resilient partial-view overlay membership, and **Plumtree** (Leitão, Pereira, & Rodrigues, SRDS 2007) for self-healing epidemic broadcast trees.

In **November 2026**, `iroh-gossip` shipped two transformative releases—**`0.102.0` (Nov 3, 2026)** and **`0.103.0` (Nov 16, 2026)** ([`iroh-gossip` CHANGELOG](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md))—that hardened the actor and protocol core for real-world hostile/lossy P2P swarms:

1. **Slow-Peer Isolation & Actor Liveness (`0.102.0`):** Replaced blocking sends with a per-peer send queue so a slow peer, busy publisher, or stalled stream header can no longer block the gossip actor (`#185`, `#186`), capped stored addresses per peer (`#215`), rejected oversized messages at the API boundary (`#187`), and added graceful shutdown without panics (`#183`).
2. **Protocol & Paper-Claim Hardening (`0.102.0`–`0.103.0`):** Added explicit rejoin-when-alone and early shuffling with tests verifying the original HyParView/Plumtree paper claims (`#191`), backed off and bounded short active-view refills (`#196`), stabilized newly grafted Plumtree peers (`#207`), and derived per-topic wanted peers directly from HyParView (`#229`).
3. **Cleaner Sans-IO Core & Dependency Slimming (`0.103.0`):** Refactored the sans-IO `proto` state machine to write outputs into an **`IO` trait** (`#228`), **removed the `rpc` feature and `irpc` dependency entirely** (`#224`), added **`Builder::max_peer_streams`** for higher topic concurrency per peer (`#249`), and closed streams promptly when a topic no longer wants a peer (`#250`).

## 2. Protocol Theory: HyParView + Plumtree Architecture

`iroh-gossip` strictly separates **pure protocol state (`proto`, sans-IO)** from **async QUIC transport (`net`, enabled by default)** ([Lib.rs `iroh-gossip`](https://lib.rs/crates/iroh-gossip)). Understanding both underlying papers explains why `0.102.0`–`0.103.0`'s fixes matter operationally:

### 2.1 HyParView Partial-View Membership (Leitão et al., DSN 2007)

HyParView maintains overlay connectivity under extreme churn—the original paper demonstrates **`>90%` broadcast delivery even when `95%` of nodes fail**—by splitting each node's membership state into two views ([HyParView Docs](https://hyparview.hexdocs.pm/); [Partisan HyParView](https://partisan.hexdocs.pm/partisan_hyparview_peer_service_manager.html)):

- **Active View** (paper default `log(N) + 1`, typically `5`–`6` peers): A small, **symmetric** set of peers holding live transport connections (QUIC in `iroh-gossip`). Symmetry (`A ∈ active(B) ⇔ B ∈ active(A)`) is the core connectivity invariant; lost control messages during churn can create one-sided links unless repaired via periodic `NEIGHBOR` assertions or rejoin logic.
- **Passive View** (paper default `K · (log(N) + 1)`, typically `30` peers): A larger reserve of unconnected peer addresses refreshed periodically via `SHUFFLE` exchanges (`ka = 3` active + `kp = 4` passive samples) so failed active peers can be replaced immediately via `NEIGHBOR` promotion.
- **Random-Walk Joins (`ARWL` / `PRWL`):** Joining contacts emit a `FORWARD_JOIN` random walk with Active Random Walk Length (`ARWL = 6`) and Passive Random Walk Length (`PRWL = 3`) so new peers spread across the overlay rather than clustering around a single bootstrap node.

### 2.2 Plumtree Epidemic Broadcast Trees (Leitão et al., SRDS 2007)

Layered atop HyParView's active view, **Plumtree (Push-Lazy-Push Multicast Tree)** dynamically partitions a node's active neighbors into two sets ([Gossip-Based Broadcast Thesis](https://asc.di.fct.unl.pt/~jleitao/pdf/masterthesis-leitao.pdf)):

- **Eager Push Peers (Spanning Tree):** Receive full message payloads immediately, minimizing hop latency. When a node receives a duplicate full payload, it sends a `PRUNE` message to demote that redundant link to lazy push—converging toward an efficient spanning tree.
- **Lazy Push Peers (Redundancy & Healing):** Receive only lightweight message-ID announcements (`IHAVE`). If a node sees an `IHAVE` for a message it did not receive within a timeout window (indicating a broken tree branch or partition), it sends a `GRAFT` message to pull the missing payload and promote that peer back into its eager-push set.

## 3. `iroh-gossip` Release Evolution (`0.97.0` → `0.103.0`, Mar – Nov 2026)

| Release                | Date                 | Key Changes ([`iroh-gossip` CHANGELOG](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md))                                                                                                                                                                                                                                                                                                                                                                                              |
| :--------------------- | :------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`0.97.0`**           | Mar 16, 2026         | Updated to `iroh@0.97`; added message-ID cache eviction (`#128`) to bound memory on long-lived swarms.                                                                                                                                                                                                                                                                                                                                                                                                  |
| **`0.98.0`**           | Apr 20, 2026         | Replaced `tokio::task::JoinSet` with `n0_future::task::JoinSet` in `SendLoop` (`#138`, aligning with cross-runtime / Wasm futures).                                                                                                                                                                                                                                                                                                                                                                     |
| **`0.99.0`–`0.101.0`** | May 8 – Jun 15, 2026 | Tracked `iroh` + `noq` `1.0-rc.0` → `1.0-rc.1` → **`iroh 1.0`** GA (`#148`).                                                                                                                                                                                                                                                                                                                                                                                                                            |
| **`0.102.0`**          | Nov 3, 2026          | **Major hardening release:** non-blocking per-peer send queue (`#185`), stall-resistant publisher/stream-header handling (`#186`), rejoin-when-alone & paper-claim tests (`#191`), recent-neighbor rejoin (`#192`), active-view refill backoff (`#196`), newly grafted peer stability (`#207`), per-peer address cap (`#215`), API-level oversized message rejection (`#187`), `FxHashMap` & allocation reductions (`#220`, `#221`), non-exhaustive enums/metrics (`#198`), graceful shutdown (`#183`). |
| **`0.103.0`**          | Nov 16, 2026         | **`Builder::max_peer_streams`** for multi-topic peers (`#249`), finish streams when topic drops peer (`#250`), sans-IO `proto` `IO` trait output (`#228`), derive topic-wanted peers from HyParView (`#229`), **removed `rpc` feature & `irpc` dependency** (`#224`), cleaned public API (`#248`).                                                                                                                                                                                                      |

## 4. Failure Modes & Production Engineering Lessons

The `0.102.0`–`0.103.0` changelog reads like a field manual of real-world P2P gossip failure modes:

1. **Head-of-Line Actor Stalls from Slow Peers (`#185`, `#186`):** A single congested peer or stalled QUIC stream header previously blocked the central gossip actor loop, starving healthy peers across all topics. Decoupling per-peer outbound queues from the actor loop is mandatory in any multi-peer overlay.
2. **Active-View Refill Storms & Isolated Nodes (`#191`, `#192`, `#196`, `#217`):** Under high churn or transient partitions, nodes with a short active view can hammer passive peers with `NEIGHBOR` requests unless refills are rate-limited with backoff (`#196`); conversely, a node whose active view empties completely must detect isolation and rejoin via recent neighbors (`#191`, `#192`) while retrying a lost `JOIN` once (`#217`).
3. **Tree Flapping on Newly Grafted Links (`#207`):** Without hysteresis on newly grafted Plumtree peers, transient duplicate arrivals immediately prune the fresh branch before the tree stabilizes.
4. **Unbounded State Growth (`#128`, `#187`, `#215`):** Long-running P2P nodes must bound every untrusted dimension: message-ID deduplication caches (`#128`), maximum message payload sizes (`#187`), stored addresses per peer (`#215`), and concurrent QUIC streams per peer (`#249`).
5. **No Built-In Persistence, Ordering, or Access Control:** By design, `iroh-gossip` provides **best-effort ephemeral pub/sub** (anyone who knows a 32-byte `TopicId` and bootstrap peer can join). Durable sync, causal ordering, and cryptographic authorization must be layered above it (e.g., `Automerge` + `Keyhive` or `Willow` range reconciliation).

## 5. Cross-Platform, Wasm & Relevance to `developing-today/code` (`id`, `Fleet`, `Super`)

- **Wasm & Cross-Runtime Readiness:** Moving `SendLoop` to `n0_future::task::JoinSet` (`0.98.0`), decoupling `proto` behind a pure sans-IO `IO` trait (`0.103.0`), and dropping `irpc` (`0.103.0`) shrink dependency weight and make deterministic simulation testing (DST) of the gossip state machine straightforward without spinning up real QUIC sockets.
- **Upgrade Gate for `id` & `Fleet`:** Any service using `iroh-gossip` over `iroh 1.x` (see [Iroh 1.0 Wire/API Stability](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md) and [Iroh Modular Stack Production Gate](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)) should pin **`iroh-gossip >= 0.103.0`** to pick up slow-peer isolation (`#185`), active-view backoff (`#196`), `Builder::max_peer_streams` (`#249`) for multi-document `id` rooms, and `irpc` removal (`#224`).
- **Pairing with `id` Sync & `Fleet` Coordination:** Use `iroh-gossip` strictly as the **low-latency notification/head-announcement bus** (broadcasting CRDT heads, `Keyhive` capability updates, or blob hashes) paired with durable state reconciliation (`Automerge` / `Subduction` or `iroh-blobs`), while relying on `iroh 1.5–1.7` post-quantum transport (`X25519MLKEM768`) and hardened relays underneath (see [Iroh 1.5–1.7 PQ & Relay v3](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) and [Automerge 3.6 + Keyhive + Subduction](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)).

## 6. Related Catalog Entries

- [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [Iroh 1.5–1.7: Post-Quantum `X25519MLKEM768`, Relay v3 & `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [Iroh Modular Stack Production Gate: `gossip 0.103`, `blobs 0.105` vs `0.35`, `docs` `redb` & `blake3 1.8.9`](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
- [Iroh 1.4.2 Relay WebSocket Close DoS (`GHSA-9cgq-f6jg-g7w6`) & Hardening (2026)](./iroh-142-relay-websocket-close-dos-ghsa-9cgq-f6jg-g7w6-and-hardening-2026.md)
- [Freenet 1.0 & `freenet-core` v0.21.78 (Dec 2026): Wasmtime Contracts, Plumtree, PQ QUIC & Small-World Routing](./freenet-10-and-freenet-core-v02178-dec-2026-wasmtime-contracts-delegates-plumtree-pq-quic-and-small-world-routing-vs-iroh-and-willow-for-id-and-launchpad-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive Padmé Zeroization & Subduction over Iroh 1.0 (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)

## 7. Primary Sources

- [`n0-computer/iroh-gossip` `CHANGELOG.md` (`0.97.0` – `0.103.0`, through Nov 16, 2026)](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md)
- [`iroh-gossip` Crate Documentation & Metrics — Lib.rs](https://lib.rs/crates/iroh-gossip)
- [HyParView Protocol Reference (Leitão, Pereira, & Rodrigues, DSN 2007) — `hyparview` HexDocs](https://hyparview.hexdocs.pm/)
- [Partisan `partisan_hyparview_peer_service_manager` (Active/Passive Views, Symmetry Maintenance & Epochs)](https://partisan.hexdocs.pm/partisan_hyparview_peer_service_manager.html)
- [João Leitão — _Gossip-Based Broadcast Protocols_ (HyParView & Plumtree Thesis, UNL)](https://asc.di.fct.unl.pt/~jleitao/pdf/masterthesis-leitao.pdf)
- [Papers We Love: _HyParView: A Membership Protocol for Reliable Gossip-Based Broadcast_](https://paperswelove.org/papers/hyparview-a-membership-protocol-for-reliable-gossi-7f755d23/)
