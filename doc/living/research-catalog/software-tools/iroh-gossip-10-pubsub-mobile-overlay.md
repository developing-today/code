---
slug: iroh-gossip-10-pubsub-mobile-overlay
title: "iroh-gossip Road to 1.0 (Nov 2026): Phone-Friendly P2P Pub/Sub Overlays"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - iroh-10-to-14-quic-multipath-blobs-security-2026.md
  - iroh-10-dial-keys-not-ips-websocket-relays-and-iroh-gossip-0102-2026.md
  - iroh-10-upgrade-audit-before-035-relay-sunset-for-id.md
  - android-16kb-alignment-ci-check-for-id-mobile.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# `iroh-gossip` Road to `1.0` (Nov 2026): Phone-Friendly P2P Pub/Sub Overlays

## Summary

Layered over [`iroh` QUIC endpoints](iroh-10-to-14-quic-multipath-blobs-security-2026.md) via `iroh_gossip::ALPN`, **`iroh-gossip`** implements HyParView partial-view membership plus Plumtree epidemic broadcast trees so swarms of up to a few thousand peers can exchange pub/sub messages within mobile phone memory and battery budgets ([`docs.iroh.computer/connecting/gossip`](https://docs.iroh.computer/connecting/gossip)). The **November 3, 2026 `0.102.0` release** ([`iroh.computer/blog/iroh-gossip-road-to-1-0`](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)) is the final release on the pre-`1.0` wire protocol: it fixes slow-peer head-of-line blocking (cutting healthy-node latency from `12 s` to `20 ms` in `patchbay` simulations), adds automatic neighbor rejoin and idle connection reaping, and defines the `1.0` wire-breaking roadmap (app-level opaque peer auth tokens, per-sender broadcast trees at `~1.4 KB`/tree, and single-connection-per-peer cleanup). Crucially, a direct audit of `developing-today/code` shows `pkgs/id` is currently pinned at `iroh-gossip 0.101.0` (held back by `iroh-docs 0.101.0`) while `pkgs/dht` already uses `0.103`.

## Architecture & Protocol Mechanics

### HyParView + Plumtree Over `iroh::Router`

`iroh-gossip` splits overlay maintenance and message dissemination into two classic epidemic protocols running over a single `iroh` QUIC `Endpoint` and `Router`:

1. **Membership Layer (HyParView)**: Each peer maintains only a small partial view of active and passive neighbors rather than global topic membership, keeping memory and join/leave churn bounded on phones. Topics are 32-byte `TopicId` hashes (e.g., `SHA-256` of a scoped group/document name); peers join by supplying bootstrap peer IDs (static list, `EndpointTicket`, or rendezvous/address lookup) and calling `receiver.joined().await?` before broadcasting.
2. **Broadcast Layer (Plumtree)**: Forms an epidemic broadcast tree using **eager push** links for low-latency payload delivery and **lazy push** (`IHAVE`/`GRAFT`) links for redundancy and tree repair when links drop.
3. **Wire Evolution (`0.101` → `0.102.0` → `1.0`)**:
   - **`0.102.0` (Nov 3, 2026 — Last Pre-`1.0` Wire Release)**:
     - **Backpressure & Slow-Peer Isolation (`#185`)**: A broadcast waits at most `100 ms` at a time while queues to all eager neighbors of its topic are half full; a full send queue drops data for that slow peer rather than stalling healthy peers. A membership message that does not fit, or a write stalled for `60 s`, closes that peer's connection.
     - **Payload Guard (`#187`)**: `broadcast` and `broadcast_neighbors` return `ApiError::TooLarge` for payloads exceeding `max_content_size`.
     - **Idle Connection Reaping & `0.101` Compatibility (`#178`, `#189`, `#206`)**: Closes connections `10 s` after neither side has an active stream (including connections passed via `Gossip::handle_connection`, which now expects an accepted server-side connection). Because `<= 0.101` nodes suffer from bug `#155` (keeping a dead handle when a non-neighbor closes a connection), `0.102` sets a stream-header flag (`"I can handle closed connections"`) and only closes idle connections to peers advertising that flag; connections to `<= 0.101` nodes remain open.
     - **Self-Healing Rejoin (`#192`, `#217`)**: A node that loses all neighbors now automatically rejoins through its original bootstrap peers and one recent neighbor; unanswered joins retry once after `10 s`.
   - **Planned `iroh-gossip 1.0` Wire-Breaking Changes**:
     - **App-Level Topic Authorization Tokens**: `iroh-gossip` will accept an opaque byte token per peer (shared secret, signed capability, etc.) evaluated solely by the application. Until accepted, a peer receives only membership messages and **zero data payloads**; tokens are never forwarded to third peers.
     - **Per-Sender Broadcast Trees**: Each message tags its sender's tree; nodes track eager/lazy links per tree (`~1.4 KB` per tree in n0's prototype) with an LRU cap so idle trees are evicted (eviction costs one flood on that sender's next message).
     - **Single Connection Per Peer**: Consolidates traffic onto one QUIC connection per peer so connection teardown cleanly ends the session on both sides and removes the `0.102` compatibility flag.

## Benchmarks & Simulation Performance (`patchbay`)

In n0's [`patchbay` network simulator](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0) (10 gossip nodes with a subset constrained to slow `1 Mbit/s` links; publisher sending `1 KB` messages for `60 s`; median of 3 runs):

| Metric                                     | `iroh-gossip 0.101`  | `iroh-gossip 0.102.0`              | Operational Impact                                                             |
| ------------------------------------------ | -------------------- | ---------------------------------- | ------------------------------------------------------------------------------ |
| Healthy-Node Delivery Latency              | `12 s`               | `20 ms`                            | Eliminates slow-peer head-of-line blocking across the swarm                    |
| Publisher Send Rate Under Slow Peers       | `30%–75%` of target  | `~100%` (full rate)                | Slow mobile/cellular peers no longer throttle desktop/server publishers        |
| Slow-Peer Message Count (Sampled Scenario) | `4092`               | `3979`                             | Slow nodes still receive near-link-capacity volume without dragging down peers |
| Idle Connection Teardown                   | Leaked open (`#155`) | `10 s` idle close (`0.102+` peers) | Directly reduces mobile socket/radio wakeups once peers upgrade off `0.101`    |

## Trade-Offs & Failure Modes

- **No Broker Authority or Durable History**: Unlike Kafka/MQTT/NATS, `iroh-gossip` provides eventual best-effort broadcast with no server-side persistence or strict ordering. Applications like `id` must pair gossip notifications with durable content-addressed sync (`iroh-blobs` / `p2panda` / `id-sync` journals) to recover missed messages after sleep.
- **Pre-`1.0` Topic Flooding Risk**: Until `1.0` app-level auth tokens land, anyone knowing a `TopicId` and a bootstrap peer can join and inject messages; applications must verify cryptographic signatures (e.g., Ed25519 / `id-grants` capabilities) at the application layer and avoid treating `TopicId` secrecy as sufficient authorization (see [Fail-Closed Security Principles](../crosscutting/security-fail-closed-jurisdictions.md)).
- **`0.101` Compatibility Leak Penalty**: In mixed swarms (`0.101` + `0.102/0.103`), newer nodes intentionally skip the `10 s` idle close for `0.101` peers to avoid triggering `#155`, keeping extra QUIC connections alive until the `0.101` peers upgrade.

## Cross-Platform, Wasm & Android Implications

- **Android Wi-Fi ↔ 5G Churn & Battery**: Underneath `iroh-gossip`, `iroh 1.x` provides QUIC Multipath (introduced in `0.96.0`) and `10 s` idle connection reaping (`0.102.0+`), while `#192` auto-rejoin recovers isolated phones after Doze mode or tunnel handoffs without app-level re-subscribe boilerplate. However, on Android 15+ devices, native Rust libraries embedding `iroh-gossip` must also satisfy 16 KB ELF page alignment ([`android-16kb-alignment-ci-check-for-id-mobile.md`](android-16kb-alignment-ci-check-for-id-mobile.md)).
- **Browser Wasm**: `iroh` compiles to Wasm over WebSocket/WebTransport relays, enabling browser tabs to participate in gossip topics via relays, though tab background throttling can trigger the `60 s` stalled-write disconnect in `0.102.0+`—making `#192` auto-rejoin essential on web resume.

## Concrete Relevance to `developing-today/code`

- **`id` (Live Repo Audit Finding)**: At `base_sha` `78f3342018e7`, `pkgs/id/Cargo.lock` resolves `iroh = 1.7.0` but pins **`iroh-gossip = 0.101.0`** (across `id`, `id-cli`, `id-store`, `id-sync`, `id-web`, `id-worlds`) solely because `iroh-docs = 0.101.0` declares `iroh-gossip ^0.101.0`. Meanwhile `pkgs/dht` already uses `iroh-gossip = "0.103"`. Upgrading `id` off `0.101` (once `iroh-docs` bumps or `id-sync` decouples gossip from `iroh-docs`) is required to gain the `12 s → 20 ms` slow-peer fix, `10 s` idle socket cleanup, and `#192` mobile rejoin (see [Iroh 1.0 Upgrade Audit](iroh-10-upgrade-audit-before-035-relay-sunset-for-id.md)).
- **`Roc` & `ROC Arcade` (`#28437`)**: Ideal for lightweight multiplayer lobby discovery, presence heartbeats, and spectator chat over scoped per-room `TopicId`s, while deterministic game-state lockstep frames should travel over direct `iroh` QUIC streams/datagrams rather than gossip.
- **`Fleet`, `Launchpad` & `Super`**: `Fleet` agent status announcements and `Launchpad`/`Super` live workspace presence can use scoped gossip topics with signed payloads, backed by `id` durable state for missed-event catch-up and ready to adopt `1.0` opaque capability tokens for fail-closed peer admission.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `iroh-gossip` implements HyParView + Plumtree over `iroh_gossip::ALPN`; `0.102.0` (Nov 3, 2026) is the last release on the pre-`1.0` wire protocol; `#185` (`100 ms` backpressure, full-queue drop, `60 s` stall close), `#187` (`ApiError::TooLarge`), `#178/#189/#206` (`10 s` idle close + stream-header flag for `<= 0.101` `#155` dead handles), `#192` (auto-rejoin via bootstrap + recent neighbor), and `#217` (`10 s` unanswered join retry) are verified from `iroh.computer/blog/iroh-gossip-road-to-1-0`; in `developing-today/code` at `78f3342018e7`, `pkgs/id` pins `iroh-gossip 0.101.0` (due to `iroh-docs 0.101.0`) while `pkgs/dht` declares `iroh-gossip = "0.103"`.
- **Vendor Claims**: `patchbay` 10-node `1 Mbit/s` simulation numbers (`12 s → 20 ms`, `30%–75%` → full rate, `4092 → 3979`), `~1.4 KB`/tree prototype memory footprint, and "scales to a few thousand peers" are reported by n0 on `iroh.computer/blog` and `docs.iroh.computer`.
- **Speculation / Engineering Judgement**: Real-world Android battery draw across Wi-Fi ↔ 5G handoffs and Doze wakeups still requires on-device profiling once `pkgs/id` upgrades past `0.101.0` so the `10 s` idle connection teardown actually engages.

## Primary Citations

- [Iroh Blog — A New `iroh-gossip` Release (`0.102.0`) and the Road to `1.0` (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
- [Iroh Docs — Gossip Broadcast (`iroh-gossip` Architecture, `TopicId`, `Router` API)](https://docs.iroh.computer/connecting/gossip)
- [Iroh Blog — Release Index (`iroh 1.7.0`, `irpc 1.0`, `iroh-gossip 0.102.0`)](https://www.iroh.computer/blog)
- [LambdaClass Blog — The Wisdom of Iroh (HyParView & Plumtree Overview, Apr 9, 2025)](https://blog.lambdaclass.com/the-wisdom-of-iroh/)
