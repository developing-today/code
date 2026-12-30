---
slug: iroh-10-and-iroh-gossip-10-migration-for-id-and-fleet
title: "Planning Iroh 1.0 & Upcoming iroh-gossip 1.0 Wire-Break Migration for id & Fleet"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026.md
  - iroh-1-4-blobs-irpc-for-id-sync-transport.md
---

# Planning `Iroh 1.0` & Upcoming `iroh-gossip 1.0` Wire-Break Migration for `id` & `Fleet`

## 1. Architecture & Evolution

With `Iroh 1.0` (frozen QUIC P2P wire protocol and SemVer Rust API, decoupled from `iroh-blobs`, `iroh-docs`, and `iroh-gossip`) shipped in 2026, `n0-computer` released **`iroh-gossip 0.102.0`** on **November 3, 2026** as the final stabilization release on the legacy wire protocol before the wire-breaking **`iroh-gossip 1.0`** cutover ([Iroh Blog — `iroh-gossip 0.102.0` & Road to `1.0`](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0), [iroh-gossip CHANGELOG](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md)).

`iroh-gossip` layers a **HyParView** partial-view membership protocol and **Plumtree** epidemic broadcast tree over `iroh`'s ALPN-multiplexed QUIC connections. For `id` and `Fleet`—where mobile/laptop nodes join, roam across NATs, sleep, and reconnect to always-on homelab/cloud peers—the `0.102.0` → `1.0` transition resolves two structural limits of the legacy wire format:

1. **Head-of-Line Slow-Peer Drag & Missing Tree IDs**: In `0.101`, slow peers throttled the entire swarm (publishers dropped to `30–75%` of their send rate and healthy-node latency spiked to `12 s`). `0.102.0` introduced per-peer queue backpressure (`<= 100 ms` broadcast wait while eager-neighbor queues are half-full, dropping data for saturated peers and closing connections stalled for `60 s` in `#185`), cutting healthy-peer latency from **`12 s` → `20 ms`** ([Iroh Blog](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)). Upcoming `1.0` adds explicit **tree identifiers** per message (wire-breaking) so concurrent multi-sender trees no longer collide—early 4-sender single-machine prototypes moved **`~8×` more messages/second** ([Iroh Blog](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)).
2. **Connection Lifecycle & Extensibility**: `0.102.0` closes idle connections `10 s` after streams end (`#178`, `#189`, `#206`), gated by a backward-compatible stream header flag (`"I can handle closed connections"`) so `<= 0.101` peers do not hit a dead-handle bug (`#155`). `iroh-gossip 1.0` simplifies this to **one connection per peer** (ending the session cleanly when the connection drops), adds **opaque app-defined join tokens** (e.g., signed capabilities or shared secrets—never forwarded to third peers; unaccepted peers receive membership-only frames and zero data), and adopts an extensible wire envelope so future additions do not break swarms ([Iroh Blog](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)).

## 2. Two-Phase Rolling Upgrade Plan (`0.101` → `0.102.0` → `1.0`)

Because `iroh-gossip 1.0` breaks wire compatibility with `0.102.0`, `id` and `Fleet` must execute a **strictly staged migration** rather than a single flag day:

| Phase                              | Target Release                     | Wire Compatibility                                                  | Required App / Infra Changes                                                                                                                                                                                                                                     | Exit Gate                                                                                                                                    |
| :--------------------------------- | :--------------------------------- | :------------------------------------------------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- |
| **Phase 1: Stabilize Swarm**       | `iroh 1.x` + `iroh-gossip 0.102.0` | Backward-compatible with `<= 0.101` (header flag guards idle close) | Add wildcard arms for `#[non_exhaustive]` event/command enums & `Metrics::default()` (`#198`); handle `ApiError::TooLarge` on `broadcast`/`broadcast_neighbors` (`#187`); ensure `Gossip::handle_connection` receives server-side accepted connections (`#185`). | 100% of always-on `Fleet` relays/peers and active `id` nodes on `>= 0.102.0`; zero idle-connection leaks; rejoin recovery (`#192`) verified. |
| **Phase 2: Dual-ALPN Canary**      | `iroh-gossip 1.0` (canary)         | **Breaking** vs. `0.102.0` (new ALPN / wire envelope)               | Register both legacy (`0.102`) and `1.0` gossip ALPNs on always-on `Fleet` bridge nodes (or run an isolated canary topic); enable opaque **join tokens** carrying `id`-signed short-lived capabilities so unauthorized peers cannot pull topic data.             | Canary `Fleet` + test `id` nodes exchange events cleanly across NAT/relay paths with zero partition storms.                                  |
| **Phase 3: Cutover & Deprecation** | `iroh-gossip 1.0` (GA)             | `1.0` extensible wire format                                        | Flip default `id` sync topics to `1.0` ALPN; keep legacy `0.102` bridge alive for one release window for offline laptops/phones; retire legacy ALPN once telemetry shows `< 1%` legacy traffic.                                                                  | All active `id` devices on `1.0`; legacy bridge decommissioned.                                                                              |

## 3. Device Identity, Key Backup & Revocation Policy

In `Iroh`, a peer's 32-byte Ed25519 **Node ID** _is_ its transport identity: losing the secret key loses device identity, and leaking it allows peer impersonation ([Companion Deep Dive](iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026.md)). Before rolling `iroh-gossip 1.0` to production `id` and `Fleet` nodes, enforce a two-layer key architecture:

1. **Decouple Long-Lived User/Tenant Root from Ephemeral Device Node Keys**: Never use a single raw Iroh Node ID as the sole root of trust across devices. Each `id` device generates a hardware-backed or OS-keychain-protected Ed25519 Node ID (Android Keystore / Apple Secure Enclave / Linux TPM2 or `age`-encrypted host key on NixOS/Talos) and receives a **signed device certificate** from the user's offline/HSM root identity key.
2. **Join-Token Enforcement (`iroh-gossip 1.0`)**: Pass the signed, time-bounded device certificate (or topic capability token) inside `iroh-gossip 1.0`'s opaque join token field, and enforce fail-closed peer allowlists at the `iroh` transport layer via `EndpointHooks` (see [Iroh 1.4, `irpc 1.0` & `iroh-blobs`](iroh-1-4-blobs-irpc-for-id-sync-transport.md)).
3. **Revocation & Recovery**:
   - **Revocation**: Publish a signed device-revocation list (DRL) over the control topic and `Fleet` relay directory; nodes reject both `EndpointHooks` handshakes and `iroh-gossip 1.0` join tokens for revoked Node IDs immediately.
   - **Backup**: Back up only the **root identity seed** (encrypted offline/hardware backup), not individual per-device Iroh secret keys—if a laptop or phone is lost, revoke its Node ID and provision a fresh Node ID on replacement hardware.

## 4. Failure Modes & Operational Mitigations

- **Silent Rejoin Isolation (Fixed in `0.102.0` `#192`)**: Pre-`0.102` nodes that lost all neighbors stayed partitioned indefinitely until the app explicitly re-joined. `0.102.0` automatically rejoins via initial bootstrap peers plus recent neighbors, and runs the first backup-peer shuffle `1 s` after join (down from `1 min`) ([Iroh Blog](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)). Note: rejoin may now dial a recent neighbor not explicitly named in the latest join call—ensure firewall/allowlist rules permit previously authorized swarm peers.
- **Full-Swarm Dial Storms (`#196`)**: `0.102.0` caps concurrent reconnect dials to `3` peers with exponential backoff up to `1 min`; pair this with `Fleet`'s always-on anchor peers so mobile devices waking from doze do not overwhelm homelab relays.
- **Oversized Broadcasts (`#187`)**: `0.102.0` returns `ApiError::TooLarge` rather than silently dropping messages exceeding `max_content_size`. Keep gossip payloads strictly to compact **control/announcement frames** (hashes, CRDT heads, revocation pointers) and transfer bulk state via `iroh-blobs` BLAKE3 streaming.
- **UDP-Blocked Enterprise Networks**: When UDP hole-punching fails, `Iroh` falls back to HTTPS `:443` relays, increasing RTT; keep a self-hosted `Fleet` `iroh-relay` with WebPKI TLS so `id` nodes never depend solely on public relays.

## 5. Cross-Platform, Wasm & Android Implications

- **Android / Mobile**: Pure Rust `iroh` + `iroh-gossip` integrates via UniFFI (Kotlin/Swift) with `0.102.0`'s `10 s` idle connection close directly reducing background radio wakeups and battery drain. Handle OS background suspension by persisting recent-neighbor lists and relying on `0.102.0+` fast `1 s` shuffle on foreground resume.
- **Browser / Wasm**: Browsers cannot open raw UDP sockets for direct QUIC hole-punching; WebAssembly clients (`Launchpad` / web `id` UI) must connect via WebTransport/WebSocket bridges or terminate gossip at a local `id` daemon / `Fleet` gateway node rather than joining raw UDP P2P swarms directly.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `iroh-gossip 0.102.0` release date (`2026-11-03`), last release on legacy wire protocol, `#185` backpressure/stall-close behavior, `#187` `ApiError::TooLarge`, `#189`/`#178`/`#206` `10 s` idle close guarded by stream-header flag, `#192` automatic rejoin & `1 s` first shuffle, `#198` `#[non_exhaustive]` breaking Rust API changes, `#217` duplicate-join suppression/10 s retry, and planned `1.0` features (opaque join tokens, per-message tree IDs, single connection per peer, extensible wire format) are verified directly from [iroh.computer/blog/iroh-gossip-road-to-1-0](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0) and [n0-computer/iroh-gossip CHANGELOG](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md).
- **Vendor Claims**: The `12 s → 20 ms` healthy-node latency improvement (`0.101` vs. `0.102`) and `~8×` throughput speedup for multi-sender tree IDs come from `n0-computer`'s own single-machine / controlled benchmark tests reported in the Nov 3, 2026 blog post.
- **Speculation / Design Proposal**: Dual-ALPN bridging on `Fleet` anchor nodes and root-key/device-certificate separation for `id` revocation are architectural recommendations for `developing-today/code`, not built-in `iroh-gossip` defaults.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id`**: Pin `iroh-gossip 0.102.0` immediately to eliminate slow-peer lag and idle-connection leaks; restrict gossip frames to `< max_content_size` CRDT/blob announcements and move payload sync to `iroh-blobs`.
- **`Fleet`**: Operate at least two always-on `Iroh` anchor/relay nodes (homelab + cloud) to guarantee offline-peer catchup and host the Phase 2 dual-ALPN canary bridge during the `iroh-gossip 1.0` transition.
- **`Super` & `Launchpad`**: Consume `id` gossip events through the local daemon API rather than embedding raw gossip in browser Wasm; surface peer-connectivity and revocation status in Launchpad diagnostics.
- **`Roc`**: Keep Roc-compiled plugins decoupled from `iroh-gossip` wire internals behind a narrow `id` host capability (`publish_topic` / `subscribe_topic`) so the `0.102.0 → 1.0` wire break requires zero Roc plugin recompilation.

## 8. Related Catalog Entries

- [`Iroh 1.0` (Frozen Wire Protocol & Rust API) + `iroh-gossip 0.102.0` & `iroh-blobs` Modular Protocol Split](iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026.md)
- [`iroh 1.4.0`, `irpc 1.0` & `iroh-blobs` for `id` Sync Transport](iroh-1-4-blobs-irpc-for-id-sync-transport.md)

## 9. Primary Citations

- [Iroh Blog — A New `iroh-gossip` (`0.102.0`) Release and the Road to `1.0` (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
- [n0-computer/iroh-gossip `CHANGELOG.md` (GitHub)](https://github.com/n0-computer/iroh-gossip/blob/main/CHANGELOG.md)
- [Iroh — `iroh 1.0` Roadmap (Modular Protocol Split)](https://www.iroh.computer/roadmap)
- [Branch8 — `Iroh 1.0` Distributed Systems Protocol Guide (Nov 11, 2026)](https://branch8.com/posts/iroh-1-0-distributed-systems-protocol-apac-infrastructure)
