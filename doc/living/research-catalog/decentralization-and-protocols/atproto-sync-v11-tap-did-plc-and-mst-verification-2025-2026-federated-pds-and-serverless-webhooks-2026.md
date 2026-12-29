# AT Protocol (`atproto` Sync `v1.1`, Tap & `did:plc`, 2025–2026): Federated PDSs, MST Verification & Serverless Webhooks

- **Slug**: `atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [AT Protocol Tap Webhooks & `did:plc` 72-Hour Recovery Lessons for `id` & Cloudflare](./atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026.md)
  - [Iroh `1.0` Wire/API Stability & QNT NAT Traversal](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (`2026`)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## 1. Executive Summary & 2025–2026 Evolution

The **AT Protocol (`atproto`)** decouples identity, storage, aggregation, and application views across **Personal Data Servers (PDS)**, **Relays**, and **AppViews** ([AT Protocol Explained, Oct 24, 2026](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)). Two major 2025 milestones reshaped how third-party developers consume and verify the network:

1. **Sync `v1.1` (May 2, 2025)**: Reworked Relay validation to verify `#commit` events via **Merkle Search Tree (MST) inversion**, introduced `#sync`, removed deprecated `#handle`/`#migration`/`#tombstone` (replaced by `#identity` and `#account`), and made Relays bandwidth-bound rather than archival storage-bound — handling thousands of messages/s on ~2 vCPU, 12 GB RAM, and 30 Mbps bandwidth (plus ~hundreds of GB disk for a 24-hour backfill window) ([Relay Updates for Sync v1.1](https://atproto.com/blog/relay-updates-sync-v1-1)).
2. **Tap (Dec 12, 2025)**: Introduced an official sync daemon that closes the trust/backfill gap left by Jetstream — automating full historical backfill + live cutover, full MST integrity and cryptographic signature verification, automatic resync from the authoritative PDS on desync, and **serverless webhook delivery** (in addition to acked WebSockets) at **35–45k events/s** during full-network backfill ([Introducing Tap](https://atproto.com/blog/introducing-tap)).

## 2. Architecture: MST Repositories, `did:plc` & Sync Primitives

- **Content-Addressed Per-Account Repos**: Every account's public records live in a **Merkle Search Tree (MST)** topped by a signed commit, exportable as a single CAR file (`com.atproto.sync.getRepo`). Any reader can verify record authenticity offline without trusting the intermediary relay.
- **Two Blessed DID Methods**:
  - **`did:plc`**: Self-authenticating hash of a signed genesis operation, controlled by a priority-ordered list of 1–5 `k256` or `p256` **rotation keys** recorded in an append-only audit log at `plc.directory`. A **72-hour recovery window** lets a higher-priority rotation key nullify operations signed by a lower-priority key (including rogue PDS takeovers or tombstones).
  - **`did:web`**: Bound to HTTPS/DNS at hostname granularity; zero built-in recovery if domain control is lost.
- **Tap Discovery Modes**: Supports dynamic DID lists (`repos/add`), **`TAP_SIGNAL_COLLECTION`** (auto-tracking any repo that publishes a record in a given NSID namespace), and `TAP_FULL_NETWORK=true` (full Atmosphere mirror — terabytes and days/weeks to backfill).

## 3. Failure Modes & Design Trade-Offs

- **Public-Only by Design**: Posts, profiles, likes, follows, and blocks are public; Bluesky DMs are not E2EE, and the `atproto` spec explicitly warns against bolting on ad-hoc encryption with current primitives until non-public data specs land.
- **Jetstream Implicit-Trust Trade-Off**: Lightweight JSON consumers using Jetstream trade away MST cryptographic verification and must build their own backfill/resync logic — the exact failure mode Tap was created to fix.
- **PLC Directory Centralization**: While `did:plc` operations are cryptographically self-verifying and auditable, `plc.directory` remains a single operational directory/governance point.
- **5 MB Frame Cap & Stateless Cursors**: Firehose frames are capped at 5 MB, and raw WebSocket consumers risk silent permanent data loss on cursor desync without explicit resync logic.

## 4. Concrete Relevance to Our Projects (`id`, `Super`, `Launchpad`, Cloudflare)

- **Serverless Webhook Sync (`Tap` Pattern)**: `Tap`'s webhook delivery + `TAP_SIGNAL_COLLECTION` filtering maps directly onto **Cloudflare Workers / Durable Objects** without maintaining fragile long-lived WebSocket ingestors.
- **72-Hour Key-Rotation Recovery (`did:plc`)**: Priority-ordered rotation keys with a bounded override window are a clean, practical recovery pattern for self-hosted `id` user identities (bridging the gap between fragile single-key custody and centralized account recovery).
- **Verifiable CAR Exports**: Combining MST/BLAKE3-verified CAR snapshots with Iroh blobs enables portable, zero-trust repository migration between hosts.

## 5. Primary Citations

- [Relay Updates for Sync v1.1 — AT Protocol Blog (May 2, 2025)](https://atproto.com/blog/relay-updates-sync-v1-1)
- [Introducing Tap: Repository Synchronization Made Simple (Dec 12, 2025)](https://atproto.com/blog/introducing-tap)
- [AT Protocol Explained: Self-Hosting a PDS — Safeguard.sh (Oct 24, 2026)](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)
