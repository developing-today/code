# AT Protocol Tap Webhooks & `did:plc` 72-Hour Recovery Lessons for `id` & Cloudflare

- **Slug**: `atproto-tap-webhooks-and-did-plc-72h-recovery-lessons-for-id-and-cloudflare-2026`
- **Category**: `decentralization-and-protocols`
- **Lane**: Lane 2 — Decentralization & Protocols
- **Status**: `r2` (promoted from `r1` starter synthesis on `2026-12-27`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Tracking**: `Refs #20785`
- **Related**:
  - [AT Protocol Sync `v1.1`, Tap & `did:plc` Deep Dive](./atproto-sync-v11-tap-did-plc-and-mst-verification-2025-2026-federated-pds-and-serverless-webhooks-2026.md)
  - [Iroh `1.0` Wire/API Stability & QNT NAT Traversal](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Willow Protocol & Meadowcap Final Spec (`2026`)](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md)

## Executive Summary

Building a serverless public-catalog ingestor on Cloudflare Workers for `id` runs straight into two classic distributed-systems failure points: **stateful firehose/backfill verification** and **survivable identity key recovery**. Two primitives from the AT Protocol ecosystem—**Tap** (`bluesky-social/indigo/cmd/tap`) and **`did:plc` (`v0.3.1`)**—provide battle-tested blueprints for both:

1. **Tap as a Verification & Ordering Shock Absorber**: Instead of forcing Cloudflare Workers or Durable Objects to maintain long-lived firehose cursors and verify Merkle Search Tree (MST) proofs on raw CAR blocks under CPU/memory limits, **Tap** runs as a single Go binary (backed by SQLite or Postgres) that verifies repo structure, MST integrity, and identity signatures, unifies `com.atproto.sync.getRepo` historical backfill with live firehose events, and pushes filtered JSON to serverless **webhooks** (`TAP_WEBHOOK_URL`) where HTTP `200` acts as the delivery acknowledgment.
2. **`did:plc`'s Priority-Ordered Rotation Keys & 72-Hour Override Window**: `did:plc` (`v0.3.1`, Nov 2026) separates day-to-day signing keys from up to five priority-ordered `rotationKeys` (`secp256k1` or NIST `P-256`). Any identity update can be **nullified within 72 hours** by a recovery operation signed with a higher-priority (lower array index) rotation key, preventing single-device compromise or key loss from becoming permanent identity theft—at the cost of a public audit log and a single directory trust choke point (`plc.directory`).
3. **Hard Scope Boundary for `id`**: Because AT Protocol repositories and `did:plc` operation logs are **public-only by design**, Tap and `did:plc` patterns fit `id`'s **public catalog publishing, public creator profiles, and federation bridges**, whereas private local-first data and E2EE workspaces must stay on [Iroh](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md) and [Willow / Meadowcap](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md).

## Architecture, Protocol Mechanics & State Model

### Tap Verification, Backfill & Webhook Delivery Model

From `bluesky-social/indigo/cmd/tap/README.md` and the AT Stack guide, Tap encapsulates the stateful sync lifecycle behind a compact HTTP/WebSocket control plane:

- **HTTP Control Plane**: `GET /health`, `WS /channel`, `POST /repos/add`, `POST /repos/remove`, `GET /resolve/:did`, and `GET /info/:did` (exposing repo state, `rev`, record count, error, and retry count).
- **Network Boundary Modes**:
  - **Dynamically Configured (default)**: Tracks zero repos at boot; DIDs are added/removed via `/repos/add` and `/repos/remove`.
  - **Collection Signal (`TAP_SIGNAL_COLLECTION=com.example.nsid`)**: Auto-discovers and tracks any repo containing at least one record in the target NSID (ideal for opt-in `id` catalog declarations).
  - **Full Network (`TAP_FULL_NETWORK=true`)**: Enumerates and backfills the entire AT network (resource-intensive; takes days/weeks).
- **Strict Backfill-Before-Live Ordering**: When a repo is added, Tap fetches its full CAR snapshot via `com.atproto.sync.getRepo`, buffers concurrent firehose events in memory, delivers verified historical records (`live: false`) first, drains buffered live events on cutover, and switches to live streaming (`live: true`). Per-repo ordering permits concurrent historical batches (`H1`, `H2`) while serializing live cutover events (`L1`, `L2`) strictly one at a time between historical barriers.
- **Three Delivery Modes**:
  - **WebSocket with Acks (default, `@atproto/tap`)**: Durable cursor-free delivery; client acks each event after persistence.
  - **Fire-and-Forget (`TAP_DISABLE_ACKS=true`)**: Immediate ack on send; testing only.
  - **Serverless Webhook (`TAP_WEBHOOK_URL`)**: POSTs verified JSON events using HTTP Basic auth (`admin:<TAP_ADMIN_PASSWORD>`); an event is marked acked only when the webhook returns HTTP `200`.

### `did:plc` Operation Log & 72-Hour Recovery State Machine

Per the `did:plc` Method Specification (`v0.3.1`, November 2026):

- **Self-Authenticating Genesis**: A regular unsigned operation (`prev: null`) is serialized in **DAG-CBOR**, signed with an initial `rotationKey` (`base64url` signature), re-serialized as a signed DAG-CBOR object, hashed with SHA-256, and base32-encoded; the first 24 characters form the 32-character lowercase ASCII identifier (`did:plc:<24-chars>`, omitting digits `0`, `1`, `8`, `9`).
- **Key Separation**: Up to **5 priority-ordered `rotationKeys`** (`secp256k1` / `P-256`) govern DID control and recovery; day-to-day `verificationMethods` (signing keys) hold **zero authority** over DID rotation unless explicitly listed in `rotationKeys`.
- **72-Hour Recovery Rule**: A PLC server accepts a recovery operation that nullifies a prior update if and only if:
  1. It is submitted within **72 hours** of the to-be-invalidated operation, **and**
  2. The signature comes from a key with a **strictly lower array index** in the valid `rotationKeys` list at that point in the log than the key that signed the invalidated operation.

### Comparison: Tap Webhook + Cloudflare Worker vs. Direct Firehose Consumer

| Dimension                        | Self-Hosted Tap -> Cloudflare Worker Webhook                                | Direct Firehose / Relay in Cloudflare Durable Object                      |
| :------------------------------- | :-------------------------------------------------------------------------- | :------------------------------------------------------------------------ |
| **MST & Signature Verification** | Offloaded to Tap Go binary (CAR + MST + DID checks)                         | Must execute CAR/DAG-CBOR/MST/ECDSA verification inside Worker CPU budget |
| **Backfill vs. Live Ordering**   | Handled natively by Tap (`live: false` drain before `live: true`)           | Custom state machine required per DID in Durable Object storage           |
| **Cursor & Replay Recovery**     | Tap outbox buffers until HTTP `200` ack                                     | Durable Object must persist cursor and survive relay disconnects          |
| **Operational Footprint**        | Small Go container (SQLite/Postgres) on `Fleet` + stateless Worker receiver | Zero external VM, but high Worker/DO complexity and cold-start risk       |
| **Auth & Security Boundary**     | HTTP Basic (`TAP_ADMIN_PASSWORD`) over TLS; verify idempotency in DO/D1     | Direct public relay stream; no inbound webhook auth surface               |

## Cloudflare Workers + Durable Object Receiver Pattern (Closing the `r1` Open Gap)

For `id` public catalog publishing, the cleanest hybrid architecture puts **Tap on `Fleet`** (in `TAP_SIGNAL_COLLECTION` or `/repos/add` mode with SQLite/Postgres) and a **Cloudflare Worker + Durable Object (DO) / D1** receiver at the edge:

1. **Ingress & Auth**: The Worker verifies the `Authorization: Basic ...` header (constant-time compare against a Workers Secret matching `TAP_ADMIN_PASSWORD`) and enforces TLS-only delivery.
2. **Per-DID Idempotency in DO / D1**: Route incoming record/identity JSON events by `did` to a sharded Durable Object (or D1 transaction keyed on `(did, collection, rkey, rev)`). Because webhook delivery is **at-least-once** (retries occur if a Worker times out before returning `200`), deduplicating on `(did, rev, cid)` guarantees idempotent catalog upserts.
3. **Fast `200` Ack + Queue Fan-Out**: Persist the verified record payload into D1/R2 (or enqueue onto Cloudflare Queues for heavy search-index/thumbnail rebuilds) and return HTTP `200` immediately so Tap's outbox advances without head-of-line stalls.
4. **Optional Proof Spot-Checking**: If untrusted Tap relays are ever used, store the raw `cid` and periodically audit against the origin PDS `com.atproto.sync.getRecord` proof endpoint out-of-band rather than parsing full CAR graphs inline on every Worker request.

## Trade-Offs, Failure Modes & Benchmarks

### Failure Modes

- **Tap Beta Stability & Outbox Growth**: `indigo/cmd/tap` explicitly flags itself as **beta**. If the Cloudflare Worker webhook returns 5xx during a D1 outage or exceeds webhook throughput, Tap's outbox grows on disk until `200` responses resume; `POST /repos/remove` stops sync and deletes repo metadata but **does not purge already-buffered outbox events**, so receivers must ignore events for removed DIDs.
- **Webhook Throughput Ceiling**: Tap's own README recommends webhook mode specifically for **lower-throughput serverless environments** and `@atproto/tap` WebSocket-with-acks for higher-volume firehoses.
- **Public Rotation-Key Correlation Leak**: Because `did:plc` operation logs are completely public, reusing a hardware recovery key or cross-sharing a rotation key with a friend publicly links those DIDs as likely belonging to the same person or trust circle.
- **Single-Directory Censorship / Fork Risk**: Although anyone can cryptographically audit the full `did:plc` operation log (and the Swiss PLC Organization was founded in 2026 as a neutral steward), `plc.directory` remains a single operational directory that can refuse operations or delay inclusion.

### Scale & Throughput Signals

- **Vendor / Author Claims**: The AT Stack guide states Tap is designed for **moderate scale—millions of repos and `30k+` events/sec**—as a single Go binary backed by SQLite or Postgres. Actual webhook delivery throughput into Cloudflare Workers will be bounded far lower by HTTP round-trip latency and Worker concurrency rather than Tap's internal Go verifier.

## Cross-Platform, Wasm & Android Implications

- **Wasm / Browser (`id` Web Client)**: Browser clients should never run a full firehose/MST syncer; they consume the materialized Cloudflare D1/Worker catalog API fed by Tap, while verifying `did:plc` genesis/audit logs in Wasm only when inspecting high-trust publisher identities.
- **Android (`Launchpad`)**: Store the highest-priority recovery rotation key (index `0`) offline/hardware-backed (e.g., passkey/hardware token or printed paper seed), and keep day-to-day Android device signing keys strictly in `verificationMethods` (or a lower-priority rotation slot) so a lost or compromised phone can be revoked within `72 hours` without losing the user's `id` identity.

## Epistemic Boundaries

- **Verified Facts**:
  - `bluesky-social/indigo/cmd/tap/README.md` documents Tap's single Go binary, SQLite/Postgres backend, MST/signature verification, `com.atproto.sync.getRepo` backfill with live buffering (`live: false` before `live: true`), three boundary modes (`Dynamically Configured`, `TAP_SIGNAL_COLLECTION`, `TAP_FULL_NETWORK`), three delivery modes (WebSocket with acks, `TAP_DISABLE_ACKS`, `TAP_WEBHOOK_URL` with HTTP `200` ack and HTTP Basic auth `admin:<password>`), and beta warning.
  - The `did:plc` Method Specification (`v0.3.1`, Nov 2026) specifies 32-char lowercase base32(SHA-256(DAG-CBOR)) DIDs, up to 5 priority-ordered `rotationKeys` (`secp256k1` / `P-256`), separation from signing keys, the **72-hour lower-index recovery override window**, and public correlation risks when rotation keys are shared.
  - OpenHaven (Oct 29, 2026) documents the Swiss PLC Organization (Zug, founded 2026) as neutral steward alongside single-directory censorship/fork limits.
- **Vendor & Author Claims**:
  - Tap's "millions of repos, `30k+` events/sec" moderate-scale target comes from Bluesky's AT Stack documentation and has not been benchmarked on `Fleet` hardware or against Cloudflare Workers webhooks.
- **Speculation & Open Questions**:
  - Whether a federated multi-directory `did:plc` consensus protocol will emerge under the PLC Organization remains open; for `id`, adopting the **72-hour priority-key recovery semantics** does not require depending on `plc.directory` itself.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Identity Recovery & Public Catalog Publishing)**: Adopt `did:plc`'s **priority-ordered rotation key hierarchy + 72-hour override window** as the recovery model for `id` root identities (separating device signing keys from cold recovery keys), while keeping private documents strictly on Iroh/Willow E2EE layers. Use Tap (`TAP_SIGNAL_COLLECTION`) -> Cloudflare Worker/DO webhook for low-ops public catalog indexing.
- **`Roc` (Public Cartridge Registry)**: Published ROC Arcade cartridge manifests can be announced via public AT records and indexed into Cloudflare D1/R2 through a Tap webhook without maintaining custom crawler/backfill code.
- **`Launchpad` (Mobile Key Hygiene)**: Bind Android device keys as revocable signing keys rather than index-`0` rotation keys so phone loss triggers a clean `<= 72h` recovery rotation.
- **`Super` & `Fleet` (Self-Hosted Tap Operations)**: Run `indigo/cmd/tap` as a lightweight Go container on `Fleet` with Postgres/SQLite PVC storage, alert on outbox depth and webhook 5xx rates in `Super`, and rotate `TAP_ADMIN_PASSWORD` alongside Cloudflare Worker secrets.

## Primary Citations

- [GitHub — `bluesky-social/indigo` Tap README (`cmd/tap/README.md`)](https://github.com/bluesky-social/indigo/blob/main/cmd/tap/README.md)
- [AT Protocol Docs — The AT Stack (Tap, Relays, PDS & App Views)](https://atproto.com/guides/the-at-stack)
- [PLC Directory — `did:plc` Method Specification (`v0.3.1`, November 2026)](https://web.plc.directory/spec/v0.1/did-plc)
- [OpenHaven — `did:plc` Protocol & Governance Profile (Oct 29, 2026)](https://openhaven.net/protocols/did-plc)
